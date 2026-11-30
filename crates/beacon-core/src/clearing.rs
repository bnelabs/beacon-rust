use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::ingest::normalized_float;
use crate::model::{NetworkEdition, validate_amount};
use crate::vintage::{Certificate, Vintage};
use crate::{Result, digest, invalid};

const RUN_VERSION: u32 = 1;
const SOLVER_VERSION: &str = "eisenberg-noe-single-layer-v1";
const ABSOLUTE_TOLERANCE: f64 = 1e-10;
const RELATIVE_TOLERANCE: f64 = 8.0 * f64::EPSILON;
const MAX_ITERATIONS: u32 = 10_000;

#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Assumptions {
    pub endowment_override: Option<EndowmentOverride>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EndowmentOverride {
    pub institution: String,
    pub amount: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Solver {
    pub version: String,
    pub initial_payments: String,
    pub allocation: String,
    pub unlisted_liabilities: String,
    pub absolute_tolerance: f64,
    pub relative_tolerance: f64,
    pub max_iterations: u32,
}

impl Default for Solver {
    fn default() -> Self {
        Self {
            version: SOLVER_VERSION.to_owned(),
            initial_payments: "full_nominal".to_owned(),
            allocation: "single_layer_pro_rata".to_owned(),
            unlisted_liabilities: "zero".to_owned(),
            absolute_tolerance: ABSOLUTE_TOLERANCE,
            relative_tolerance: RELATIVE_TOLERANCE,
            max_iterations: MAX_ITERATIONS,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Run {
    pub schema_version: u32,
    pub certificate: Certificate,
    pub inputs: Vintage,
    pub assumptions: Assumptions,
    pub solver: Solver,
    pub scenario_digest: String,
    pub result: ClearingResult,
}

impl Run {
    pub fn new(inputs: Vintage, assumptions: Assumptions) -> Result<Self> {
        Self::with_checkpoints(inputs, assumptions, || Ok(()))
    }

    pub fn with_checkpoints(
        inputs: Vintage,
        mut assumptions: Assumptions,
        mut checkpoint: impl FnMut() -> Result<()>,
    ) -> Result<Self> {
        checkpoint()?;
        let certificate = inputs.certify()?;
        let edition = inputs.network.as_ref().ok_or_else(|| {
            invalid("No certified network edition was available at the as-of cutoff.")
        })?;
        if let Some(change) = &mut assumptions.endowment_override {
            validate_amount("Override amount", change.amount)?;
            change.amount = normalized_float(change.amount);
        }
        let solver = Solver::default();
        let result = clear(&edition.data, &assumptions, &solver, checkpoint)?;
        let scenario_digest = digest(&(
            &certificate.policy_version,
            &certificate.input_digest,
            &assumptions,
            &solver,
        ))?;
        Ok(Self {
            schema_version: RUN_VERSION,
            certificate,
            inputs,
            assumptions,
            solver,
            scenario_digest,
            result,
        })
    }

    pub fn replay(self) -> Result<Self> {
        if self.schema_version != RUN_VERSION || self.solver != Solver::default() {
            return Err(invalid("Unsupported result schema or solver settings."));
        }
        let replayed = Self::new(self.inputs.clone(), self.assumptions.clone())?;
        if self != replayed {
            return Err(invalid(
                "Replay differs from the exported certificate, assumptions, or results.",
            ));
        }
        Ok(replayed)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ClearingResult {
    pub institutions: Vec<InstitutionResult>,
    pub iterations: u32,
    pub converged: bool,
    pub residual_max_abs: f64,
    pub total_nominal: f64,
    pub total_paid: f64,
    pub total_shortfall: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InstitutionResult {
    pub institution: String,
    pub endowment: f64,
    pub nominal: f64,
    pub paid: f64,
    pub received: f64,
    pub shortfall: f64,
    pub creditor_loss: f64,
    pub defaulted: bool,
    pub first_default_iteration: Option<u32>,
    pub residual: f64,
    pub tolerance: f64,
}

struct Edge {
    debtor: usize,
    creditor: usize,
    amount: f64,
}

fn clear(
    edition: &NetworkEdition,
    assumptions: &Assumptions,
    solver: &Solver,
    mut checkpoint: impl FnMut() -> Result<()>,
) -> Result<ClearingResult> {
    let indices: BTreeMap<_, _> = edition
        .endowments
        .iter()
        .enumerate()
        .map(|(index, endowment)| (endowment.institution.as_str(), index))
        .collect();
    let count = indices.len();
    let mut endowments: Vec<_> = edition.endowments.iter().map(|row| row.amount).collect();
    if let Some(change) = &assumptions.endowment_override {
        let index = indices.get(change.institution.as_str()).ok_or_else(|| {
            invalid(format!(
                "Unknown institution {} for endowment override.",
                change.institution
            ))
        })?;
        endowments[*index] = change.amount;
    }
    let mut nominal = vec![0.0; count];
    let mut claims = vec![0.0; count];
    let edges: Vec<_> = edition
        .liabilities
        .iter()
        .map(|row| {
            let debtor = indices[row.debtor.as_str()];
            let creditor = indices[row.creditor.as_str()];
            nominal[debtor] += row.amount;
            claims[creditor] += row.amount;
            Edge {
                debtor,
                creditor,
                amount: row.amount,
            }
        })
        .collect();
    let total_nominal: f64 = nominal.iter().sum();
    if !total_nominal.is_finite()
        || claims
            .iter()
            .zip(&endowments)
            .any(|(a, b)| !(a + b).is_finite())
    {
        return Err(invalid(
            "The network totals exceed the solver's numeric range.",
        ));
    }
    let tolerances: Vec<_> = nominal
        .iter()
        .map(|amount| {
            solver
                .absolute_tolerance
                .max(solver.relative_tolerance * amount)
        })
        .collect();
    let mut receipts = vec![0.0; count];
    let mut next = vec![0.0; count];
    let mut payments = nominal.clone();
    let mut first_defaults = vec![None; count];
    let mut iterations = 0;

    apply_map(
        &edges,
        &nominal,
        &endowments,
        &payments,
        &mut receipts,
        &mut next,
    );
    while iterations < solver.max_iterations {
        checkpoint()?;
        iterations += 1;
        let step_small = within_tolerance(&payments, &next, &tolerances);
        std::mem::swap(&mut payments, &mut next);
        for (index, round) in first_defaults.iter_mut().enumerate() {
            if nominal[index] - payments[index] > tolerances[index] {
                round.get_or_insert(iterations);
            }
        }
        apply_map(
            &edges,
            &nominal,
            &endowments,
            &payments,
            &mut receipts,
            &mut next,
        );
        if step_small && within_tolerance(&payments, &next, &tolerances) {
            break;
        }
    }
    let converged = within_tolerance(&payments, &next, &tolerances);
    let institutions: Vec<_> = edition
        .endowments
        .iter()
        .enumerate()
        .map(|(i, row)| {
            let shortfall = nominal[i] - payments[i];
            InstitutionResult {
                institution: row.institution.clone(),
                endowment: endowments[i],
                nominal: nominal[i],
                paid: payments[i],
                received: receipts[i],
                shortfall,
                creditor_loss: (claims[i] - receipts[i]).max(0.0),
                defaulted: shortfall > tolerances[i],
                first_default_iteration: first_defaults[i],
                residual: (payments[i] - next[i]).abs(),
                tolerance: tolerances[i],
            }
        })
        .collect();
    Ok(ClearingResult {
        residual_max_abs: institutions
            .iter()
            .map(|row| row.residual)
            .fold(0.0, f64::max),
        total_nominal,
        total_paid: payments.iter().sum(),
        total_shortfall: institutions.iter().map(|row| row.shortfall).sum(),
        iterations,
        converged,
        institutions,
    })
}

fn within_tolerance(left: &[f64], right: &[f64], tolerances: &[f64]) -> bool {
    left.iter()
        .zip(right)
        .zip(tolerances)
        .all(|((a, b), tol)| (a - b).abs() <= *tol)
}

fn apply_map(
    edges: &[Edge],
    nominal: &[f64],
    endowments: &[f64],
    payments: &[f64],
    receipts: &mut [f64],
    next: &mut [f64],
) {
    receipts.fill(0.0);
    for edge in edges {
        if edge.amount != 0.0 {
            receipts[edge.creditor] += edge.amount * (payments[edge.debtor] / nominal[edge.debtor]);
        }
    }
    for (i, next_payment) in next.iter_mut().enumerate() {
        *next_payment = nominal[i].min(endowments[i] + receipts[i]);
    }
}

#[cfg(test)]
mod tests {
    use std::hint::black_box;
    use std::time::Instant;

    use crate::model::{Endowment, Liability};

    use super::*;

    fn fixed_network(count: usize) -> NetworkEdition {
        let ids: Vec<_> = (0..count).map(|i| format!("I{i:03}")).collect();
        let endowments = ids
            .iter()
            .map(|id| Endowment {
                institution: id.clone(),
                amount: 1.0,
            })
            .collect();
        let liabilities = (0..count - 1)
            .map(|i| Liability {
                debtor: ids[i].clone(),
                creditor: ids[i + 1].clone(),
                amount: 1_000.0,
            })
            .collect();
        NetworkEdition {
            period: "2024-12-31".parse().unwrap(),
            revision: 1,
            published_at: None,
            endowments,
            liabilities,
        }
    }

    #[test]
    fn an_iteration_cap_preserves_the_residual_and_nonconvergence() {
        let solver = Solver {
            max_iterations: 1,
            ..Solver::default()
        };
        let result = clear(&fixed_network(3), &Assumptions::default(), &solver, || {
            Ok(())
        })
        .unwrap();
        assert!(!result.converged);
        assert_eq!(result.iterations, 1);
        assert_eq!(result.residual_max_abs, 998.0);
    }

    #[test]
    #[ignore = "measured on the hosted Apple Silicon runner"]
    fn benchmark_single_layer() {
        let edition = fixed_network(200);
        let solver = Solver::default();
        let assumptions = Assumptions::default();
        let mut times = Vec::new();
        for _ in 0..31 {
            let start = Instant::now();
            let result =
                black_box(clear(black_box(&edition), &assumptions, &solver, || Ok(())).unwrap());
            times.push(start.elapsed());
            assert!(result.converged && result.iterations > 100);
        }
        times.sort_unstable();
        println!(
            "200 institutions, 199 liabilities, single layer, 31 solver runs. Median {:?}, max {:?}.",
            times[times.len() / 2],
            times[times.len() - 1],
        );
    }
}
