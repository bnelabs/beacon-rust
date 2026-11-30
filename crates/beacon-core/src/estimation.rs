use chrono::{DateTime, Utc};
use rand::{SeedableRng, rngs::ChaCha8Rng};
use rand_distr::{Distribution, Gamma};
use serde::{Deserialize, Serialize};

use crate::layered::{
    ClearingModel, LayeredInput, LiabilityLayer, ResultSummary, Settings as ClearingSettings,
};
use crate::model::{validate_amount, validate_id, validate_text};
use crate::{DataKind, Endowment, Liability, Result, Unit, digest, invalid};

const VERSION: u32 = 1;
const SOLVER: &str = "network-completions-v1";
const MAX_MATRIX_CELLS: usize = 1_000_000;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Inputs {
    pub schema_version: u32,
    pub title: String,
    pub source: String,
    pub as_of: DateTime<Utc>,
    pub aggregates_kind: DataKind,
    pub unit: Unit,
    pub marginal_policy: MarginalPolicy,
    pub endowment_basis: EndowmentBasis,
    pub institutions: Vec<Institution>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MarginalPolicy {
    RequireMatchingTotals,
    ScaleToSmaller,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "kind", deny_unknown_fields)]
pub enum EndowmentBasis {
    Explicit,
    RatioOfObligations { ratio: f64 },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Institution {
    pub id: String,
    pub interbank_assets: f64,
    pub interbank_obligations: f64,
    pub external_endowment: Option<f64>,
    #[serde(default)]
    pub endowment_loss_fraction: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Settings {
    pub absolute_tolerance: f64,
    pub max_balance_iterations: u32,
    pub draws: u32,
    pub concentration: f64,
    pub seed: u64,
    pub percentiles: Vec<f64>,
    pub clearing: ClearingSettings,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            absolute_tolerance: 1e-9,
            max_balance_iterations: 5_000,
            draws: 64,
            concentration: 1.0,
            seed: 42,
            percentiles: vec![5.0, 50.0, 95.0],
            clearing: ClearingSettings::default(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Run {
    pub schema_version: u32,
    pub solver_version: String,
    pub input_digest: String,
    pub scenario_digest: String,
    pub network_kind: DataKind,
    pub inputs: Inputs,
    pub settings: Settings,
    pub balance: Balance,
    pub maximum_entropy: Estimate,
    pub sparse: Estimate,
    pub draws: Vec<Draw>,
    pub structural_bands: Option<Vec<Band>>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Balance {
    pub total_assets: f64,
    pub total_obligations: f64,
    pub unmatched_total: f64,
    pub matched_total: f64,
    pub effective_tolerance: f64,
    pub asset_scaling_factor: f64,
    pub obligation_scaling_factor: f64,
    pub institutions: Vec<BalancedInstitution>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BalancedInstitution {
    pub id: String,
    pub asset_target: f64,
    pub obligation_target: f64,
    pub endowment: f64,
    pub endowment_after_shock: f64,
    pub diagonal_capacity_excess: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FitStatus {
    Reconciled,
    Unreconciled,
    InfeasibleWithoutSelfLinks,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Estimate {
    pub status: FitStatus,
    pub marginal_residual: Option<f64>,
    pub balance_steps: u32,
    pub liabilities: Vec<Liability>,
    pub clearing: Option<ResultSummary>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Draw {
    pub marginal_residual: f64,
    pub clearing_residual: Option<f64>,
    pub total_shortfall: Option<f64>,
    pub defaults: Option<usize>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Band {
    pub percentile: f64,
    pub total_shortfall: f64,
    pub default_count: f64,
}

impl Run {
    pub fn new(mut inputs: Inputs, mut settings: Settings) -> Result<Self> {
        inputs.normalize()?;
        settings.validate()?;
        settings.percentiles.sort_by(f64::total_cmp);
        if settings
            .percentiles
            .windows(2)
            .any(|pair| pair[0] == pair[1])
        {
            return Err(invalid("Declare each requested percentile once."));
        }
        let problem = Problem::new(&inputs, &settings)?;
        let rounding = problem.balance.matched_total * (8.0 * f64::EPSILON);
        let (maximum_entropy, sparse, draws) = if problem
            .balance
            .institutions
            .iter()
            .any(|row| row.diagonal_capacity_excess > rounding)
        {
            let infeasible = Estimate {
                status: FitStatus::InfeasibleWithoutSelfLinks,
                marginal_residual: None,
                balance_steps: 0,
                liabilities: Vec::new(),
                clearing: None,
            };
            (infeasible.clone(), infeasible, Vec::new())
        } else {
            let mut dense = problem.independence_prior();
            let (dense_error, iterations) =
                problem.reconcile(&mut dense, settings.max_balance_iterations);
            let maximum_entropy =
                problem.estimate(&dense, dense_error, iterations, &settings.clearing)?;
            let (sparse_matrix, allocations) = problem.sparse_allocation();
            let sparse = problem.estimate(
                &sparse_matrix,
                problem.residual(&sparse_matrix),
                allocations,
                &settings.clearing,
            )?;
            let draws = if maximum_entropy.status == FitStatus::Reconciled {
                problem.draw(&dense, &settings)?
            } else {
                Vec::new()
            };
            (maximum_entropy, sparse, draws)
        };
        let structural_bands = summarize_draws(&draws, &settings);
        let balance = problem.balance;
        let input_digest = digest(&inputs)?;
        let scenario_digest = digest(&(SOLVER, &input_digest, &settings))?;
        Ok(Self {
            schema_version: VERSION,
            solver_version: SOLVER.into(),
            input_digest,
            scenario_digest,
            network_kind: DataKind::Estimated,
            inputs,
            settings,
            balance,
            maximum_entropy,
            sparse,
            draws,
            structural_bands,
        })
    }

    pub fn replay(self) -> Result<Self> {
        if self.schema_version != VERSION || self.solver_version != SOLVER {
            return Err(invalid(
                "Unsupported estimated network result schema or solver version.",
            ));
        }
        let report = Self::new(self.inputs.clone(), self.settings.clone())?;
        if self != report {
            return Err(invalid(
                "The estimated network replay differs from the exported inputs or result.",
            ));
        }
        Ok(report)
    }
}

impl Inputs {
    pub fn example() -> Result<Self> {
        Ok(serde_json::from_slice(include_bytes!(
            "../../../fixtures/network-estimation/scenario.json"
        ))?)
    }

    fn normalize(&mut self) -> Result<()> {
        if self.schema_version != VERSION || !self.unit.is_currency() {
            return Err(invalid("Use estimation schema 1 and a supported currency."));
        }
        validate_text("Scenario title", &self.title)?;
        validate_text("Aggregate source", &self.source)?;
        let count = self.institutions.len();
        if count < 2 || count.saturating_mul(count) > MAX_MATRIX_CELLS {
            return Err(invalid("Declare between two and 1,000 institutions."));
        }
        if let EndowmentBasis::RatioOfObligations { ratio } = self.endowment_basis
            && !(0.0 < ratio && ratio <= 1.0)
        {
            return Err(invalid("The endowment ratio must be in (0, 1]."));
        }
        self.institutions.sort_unstable_by(|a, b| a.id.cmp(&b.id));
        if self
            .institutions
            .windows(2)
            .any(|rows| rows[0].id == rows[1].id)
        {
            return Err(invalid("Institution IDs must be unique."));
        }
        for row in &self.institutions {
            validate_id("Institution ID", &row.id)?;
            validate_amount("Interbank assets", row.interbank_assets)?;
            validate_amount("Interbank obligations", row.interbank_obligations)?;
            if !(0.0..=1.0).contains(&row.endowment_loss_fraction) {
                return Err(invalid(format!(
                    "The endowment shock for {} must be a fraction in [0, 1].",
                    row.id
                )));
            }
            match (self.endowment_basis, row.external_endowment) {
                (EndowmentBasis::Explicit, Some(amount)) => {
                    validate_amount("External endowment", amount)?
                }
                (EndowmentBasis::RatioOfObligations { .. }, None) => {}
                _ => {
                    return Err(invalid(format!(
                        "{} must follow the declared endowment basis.",
                        row.id
                    )));
                }
            }
        }
        Ok(())
    }
}

impl Settings {
    fn validate(&self) -> Result<()> {
        self.clearing.validate()?;
        if !self.absolute_tolerance.is_finite()
            || self.absolute_tolerance <= 0.0
            || !(1..=100_000).contains(&self.max_balance_iterations)
        {
            return Err(invalid(
                "Estimation requires a positive finite tolerance and a 1–100,000 step cap.",
            ));
        }
        if !self.concentration.is_finite()
            || self.concentration <= 0.0
            || !(1..=512).contains(&self.draws)
        {
            return Err(invalid(
                "Use a finite positive concentration and 1–512 structural draws.",
            ));
        }
        if self.percentiles.is_empty()
            || self.percentiles.iter().any(|p| !(0.0..=100.0).contains(p))
        {
            return Err(invalid("Declare at least one percentile in [0, 100]."));
        }
        Ok(())
    }
}

struct Problem<'a> {
    inputs: &'a Inputs,
    count: usize,
    balance: Balance,
    rows: Vec<f64>,
    cols: Vec<f64>,
    tight: Vec<usize>,
    fit_tolerance: f64,
    tolerance: f64,
}

impl<'a> Problem<'a> {
    fn new(inputs: &'a Inputs, settings: &Settings) -> Result<Self> {
        let total_assets: f64 = inputs
            .institutions
            .iter()
            .map(|row| row.interbank_assets)
            .sum();
        let total_obligations: f64 = inputs
            .institutions
            .iter()
            .map(|row| row.interbank_obligations)
            .sum();
        validate_amount("Total assets", total_assets)?;
        validate_amount("Total obligations", total_obligations)?;
        let total = total_assets.min(total_obligations);
        if total <= 0.0 {
            return Err(invalid(
                "Aggregate assets and obligations both need a positive total.",
            ));
        }
        let unmatched = (total_assets - total_obligations).abs();
        let numerical_tolerance = total * (8.0 * f64::EPSILON);
        let effective_tolerance = settings.absolute_tolerance.max(numerical_tolerance);
        if unmatched > effective_tolerance
            && inputs.marginal_policy == MarginalPolicy::RequireMatchingTotals
        {
            return Err(invalid(format!(
                "Aggregate assets and obligations differ by {unmatched} {}. Review the reported population or declare proportional scaling.",
                inputs.unit
            )));
        }
        let rows: Vec<f64> = inputs
            .institutions
            .iter()
            .map(|row| row.interbank_obligations / total_obligations)
            .collect();
        let cols: Vec<f64> = inputs
            .institutions
            .iter()
            .map(|row| row.interbank_assets / total_assets)
            .collect();
        let institutions: Vec<_> = inputs
            .institutions
            .iter()
            .zip(rows.iter().zip(&cols))
            .map(|(row, (&obligations, &assets))| {
                let obligation_target = obligations * total;
                let endowment = match inputs.endowment_basis {
                    EndowmentBasis::Explicit => row.external_endowment.unwrap_or_default(),
                    EndowmentBasis::RatioOfObligations { ratio } => obligation_target * ratio,
                };
                BalancedInstitution {
                    id: row.id.clone(),
                    asset_target: assets * total,
                    obligation_target,
                    endowment,
                    endowment_after_shock: endowment * (1.0 - row.endowment_loss_fraction),
                    diagonal_capacity_excess: (assets + obligations - 1.0).max(0.0) * total,
                }
            })
            .collect();
        let tolerance = effective_tolerance / total;
        let fit_tolerance = tolerance
            .min(settings.clearing.absolute_tolerance / total)
            .max(8.0 * f64::EPSILON);
        let tight = rows
            .iter()
            .zip(&cols)
            .enumerate()
            .filter_map(|(index, (row, col))| {
                ((row + col - 1.0).abs() <= 8.0 * f64::EPSILON).then_some(index)
            })
            .collect();
        Ok(Self {
            inputs,
            count: inputs.institutions.len(),
            balance: Balance {
                total_assets,
                total_obligations,
                unmatched_total: unmatched,
                matched_total: total,
                effective_tolerance,
                asset_scaling_factor: total / total_assets,
                obligation_scaling_factor: total / total_obligations,
                institutions,
            },
            rows,
            cols,
            tight,
            fit_tolerance,
            tolerance,
        })
    }

    fn independence_prior(&self) -> Vec<f64> {
        let mut matrix = vec![0.0; self.count * self.count];
        for (i, row) in matrix.chunks_exact_mut(self.count).enumerate() {
            for (j, value) in row.iter_mut().enumerate() {
                if i != j && self.tight.iter().all(|&node| node == i || node == j) {
                    *value = self.rows[i] * self.cols[j];
                }
            }
        }
        matrix
    }

    fn residual(&self, matrix: &[f64]) -> f64 {
        let mut columns = vec![0.0; self.count];
        let mut worst: f64 = 0.0;
        for (row, target) in matrix.chunks_exact(self.count).zip(&self.rows) {
            worst = worst.max((row.iter().sum::<f64>() - target).abs());
            for (column, value) in columns.iter_mut().zip(row) {
                *column += value;
            }
        }
        for (sum, target) in columns.iter().zip(&self.cols) {
            worst = worst.max((sum - target).abs());
        }
        worst
    }

    fn reconcile(&self, matrix: &mut [f64], limit: u32) -> (f64, u32) {
        let mut columns = vec![0.0; self.count];
        let mut residual = self.residual(matrix);
        for step in 1..=limit {
            columns.fill(0.0);
            for (row, target) in matrix.chunks_exact_mut(self.count).zip(&self.rows) {
                let sum: f64 = row.iter().sum();
                if sum > 0.0 {
                    for (value, column) in row.iter_mut().zip(&mut columns) {
                        *value = (*value / sum) * target;
                        *column += *value;
                    }
                }
            }
            for row in matrix.chunks_exact_mut(self.count) {
                for ((value, &sum), target) in row.iter_mut().zip(&columns).zip(&self.cols) {
                    if sum > 0.0 {
                        *value = (*value / sum) * target;
                    }
                }
            }
            residual = self.residual(matrix);
            if residual <= self.fit_tolerance {
                return (residual, step);
            }
        }
        (residual, limit)
    }

    fn sparse_allocation(&self) -> (Vec<f64>, u32) {
        let mut matrix = vec![0.0; self.count * self.count];
        let mut rows = self.rows.clone();
        let mut cols = self.cols.clone();
        let mut joint = Vec::with_capacity(self.count);
        let mut steps = 0;
        while steps < 3 * self.count {
            let (i, &owed) = rows
                .iter()
                .enumerate()
                .max_by(|(i, a), (j, b)| a.total_cmp(b).then_with(|| j.cmp(i)))
                .expect("the network has institutions");
            if owed <= self.fit_tolerance {
                break;
            }
            let remaining: f64 = rows.iter().sum();
            joint.clear();
            joint.extend(
                rows.iter()
                    .zip(&cols)
                    .enumerate()
                    .map(|(index, (row, col))| (index, row + col)),
            );
            joint.sort_unstable_by(|(_, a), (_, b)| b.total_cmp(a));
            let mut creditor = i;
            let mut amount = 0.0;
            for (j, &claim) in cols.iter().enumerate().filter(|(j, _)| *j != i) {
                // Preserve the remaining network's no-self-link feasibility.
                let largest_other = joint
                    .iter()
                    .find(|(index, _)| *index != i && *index != j)
                    .map_or(0.0, |(_, total)| *total);
                let slack = (remaining - largest_other).max(0.0);
                let candidate = owed.min(claim).min(slack);
                if candidate > amount {
                    creditor = j;
                    amount = candidate;
                }
            }
            if amount == 0.0 {
                break;
            }
            matrix[i * self.count + creditor] += amount;
            rows[i] -= amount;
            cols[creditor] -= amount;
            steps += 1;
        }
        (matrix, steps as u32)
    }

    fn estimate(
        &self,
        matrix: &[f64],
        residual: f64,
        steps: u32,
        settings: &ClearingSettings,
    ) -> Result<Estimate> {
        let mut network = self.network(matrix);
        let (status, clearing) = if residual <= self.tolerance {
            (
                FitStatus::Reconciled,
                Some(Self::clear(&network, settings)?),
            )
        } else {
            (FitStatus::Unreconciled, None)
        };
        Ok(Estimate {
            status,
            marginal_residual: Some(residual * self.balance.matched_total),
            balance_steps: steps,
            liabilities: network.layers.remove(0).liabilities,
            clearing,
        })
    }

    fn draw(&self, baseline: &[f64], settings: &Settings) -> Result<Vec<Draw>> {
        // Normalizing all gamma weights by a common factor cancels in the first row fit.
        let gamma =
            Gamma::new(settings.concentration, 1.0 / settings.concentration).map_err(|_| {
                invalid("Structural concentration is outside the supported numeric range.")
            })?;
        let mut rng = ChaCha8Rng::seed_from_u64(settings.seed);
        let mut draws = Vec::with_capacity(settings.draws as usize);
        let mut matrix = vec![0.0; baseline.len()];
        for _ in 0..settings.draws {
            for (&value, target) in baseline.iter().zip(&mut matrix) {
                *target = if value > 0.0 {
                    value * gamma.sample(&mut rng)
                } else {
                    0.0
                };
                if !target.is_finite() {
                    return Err(invalid("A sampled structure exceeds the numeric range."));
                }
            }
            let (residual, _) = self.reconcile(&mut matrix, settings.max_balance_iterations);
            let mut draw = Draw {
                marginal_residual: residual * self.balance.matched_total,
                clearing_residual: None,
                total_shortfall: None,
                defaults: None,
            };
            if residual <= self.tolerance {
                let result = Self::clear(&self.network(&matrix), &settings.clearing)?;
                draw.clearing_residual = Some(result.residual_max_abs);
                if result.converged {
                    draw.total_shortfall = Some(result.total_shortfall);
                    draw.defaults = Some(
                        result
                            .institutions
                            .iter()
                            .filter(|row| row.default_cause.is_some())
                            .count(),
                    );
                }
            }
            draws.push(draw);
        }
        Ok(draws)
    }

    fn network(&self, matrix: &[f64]) -> LayeredInput {
        let institutions = &self.balance.institutions;
        let endowments = institutions
            .iter()
            .map(|row| Endowment {
                institution: row.id.clone(),
                amount: row.endowment_after_shock,
            })
            .collect();
        let mut liabilities = Vec::new();
        for (debtor, row) in matrix.chunks_exact(self.count).enumerate() {
            for (creditor, value) in row.iter().enumerate() {
                let amount = *value * self.balance.matched_total;
                if amount > 0.0 {
                    liabilities.push(Liability {
                        debtor: institutions[debtor].id.clone(),
                        creditor: institutions[creditor].id.clone(),
                        amount,
                    });
                }
            }
        }
        LayeredInput {
            schema_version: VERSION,
            title: self.inputs.title.clone(),
            source: self.inputs.source.clone(),
            data_kind: DataKind::Estimated,
            as_of: self.inputs.as_of,
            unit: self.inputs.unit,
            endowments,
            layers: vec![LiabilityLayer {
                id: "estimated".into(),
                seniority: 0,
                liabilities,
            }],
        }
    }

    fn clear(input: &LayeredInput, settings: &ClearingSettings) -> Result<ResultSummary> {
        let model = ClearingModel::new(input)?;
        Ok(model.clear(input, settings, false))
    }
}

fn summarize_draws(draws: &[Draw], settings: &Settings) -> Option<Vec<Band>> {
    if draws.len() != settings.draws as usize {
        return None;
    }
    let mut shortfall = draws
        .iter()
        .map(|draw| draw.total_shortfall)
        .collect::<Option<Vec<_>>>()?;
    let mut defaults = draws
        .iter()
        .map(|draw| draw.defaults.map(|count| count as f64))
        .collect::<Option<Vec<_>>>()?;
    shortfall.sort_by(f64::total_cmp);
    defaults.sort_by(f64::total_cmp);
    Some(
        settings
            .percentiles
            .iter()
            .map(|&p| Band {
                percentile: p,
                total_shortfall: percentile(&shortfall, p),
                default_count: percentile(&defaults, p),
            })
            .collect(),
    )
}

fn percentile(values: &[f64], percent: f64) -> f64 {
    let index = (values.len() - 1) as f64 * (percent / 100.0);
    let lower = index.floor() as usize;
    let upper = index.ceil() as usize;
    values[lower] + (values[upper] - values[lower]) * index.fract()
}
