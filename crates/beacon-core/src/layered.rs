use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::ingest::normalized_float;
use crate::model::{validate_amount, validate_id, validate_text};
use crate::{DataKind, Endowment, Liability, Result, Unit, digest, invalid};

const INPUT_VERSION: u32 = 1;
const MAX_SLOTS: usize = 1_000_000;
const MAX_ITERATIONS: u32 = 100_000;
const SOLVER_VERSION: &str = "eisenberg-noe-layered-v1";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LayeredInput {
    pub schema_version: u32,
    pub title: String,
    pub source: String,
    pub data_kind: DataKind,
    pub as_of: DateTime<Utc>,
    pub unit: Unit,
    pub endowments: Vec<Endowment>,
    pub layers: Vec<LiabilityLayer>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LiabilityLayer {
    pub id: String,
    pub seniority: u32,
    pub liabilities: Vec<Liability>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Settings {
    pub absolute_tolerance: f64,
    pub relative_tolerance: f64,
    pub max_iterations: u32,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            absolute_tolerance: 1e-10,
            relative_tolerance: 8.0 * f64::EPSILON,
            max_iterations: 10_000,
        }
    }
}

impl Settings {
    pub(crate) fn validate(&self) -> Result<()> {
        if !self.absolute_tolerance.is_finite()
            || self.absolute_tolerance <= 0.0
            || !self.relative_tolerance.is_finite()
            || !(0.0..1.0).contains(&self.relative_tolerance)
            || !(1..=MAX_ITERATIONS).contains(&self.max_iterations)
        {
            return Err(invalid(
                "Layered solver settings require a positive finite absolute tolerance, a relative tolerance in [0, 1), and 1 to 100,000 iterations.",
            ));
        }
        Ok(())
    }

    fn tolerance(&self, nominal: f64) -> f64 {
        self.absolute_tolerance
            .max(self.relative_tolerance * nominal)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LayeredRun {
    pub schema_version: u32,
    pub solver_version: String,
    pub input_digest: String,
    pub scenario_digest: String,
    pub inputs: LayeredInput,
    pub settings: Settings,
    pub result: ResultSummary,
}

impl LayeredRun {
    pub fn new(mut input: LayeredInput, settings: Settings) -> Result<Self> {
        settings.validate()?;
        input.normalize()?;
        let model = ClearingModel::new(&input)?;
        let result = model.clear(&input, &settings, true);
        let input_digest = digest(&input)?;
        let scenario_digest = digest(&(SOLVER_VERSION, &input_digest, &settings))?;
        Ok(Self {
            schema_version: INPUT_VERSION,
            solver_version: SOLVER_VERSION.to_owned(),
            input_digest,
            scenario_digest,
            inputs: input,
            settings,
            result,
        })
    }

    pub fn replay(self) -> Result<Self> {
        if self.schema_version != INPUT_VERSION || self.solver_version != SOLVER_VERSION {
            return Err(invalid(
                "Unsupported layered result schema or solver version.",
            ));
        }
        let replayed = Self::new(self.inputs.clone(), self.settings.clone())?;
        if self != replayed {
            return Err(invalid(
                "Layered replay differs from the exported input, settings, or results.",
            ));
        }
        Ok(replayed)
    }
}

impl LayeredInput {
    pub fn example() -> Result<Self> {
        Ok(serde_json::from_slice(include_bytes!(
            "../../../fixtures/layered-clearing/scenario.json"
        ))?)
    }

    pub(crate) fn normalize(&mut self) -> Result<()> {
        if self.schema_version != INPUT_VERSION {
            return Err(invalid(format!(
                "Unsupported layered input schema version {}.",
                self.schema_version
            )));
        }
        validate_text("Layered scenario title", &self.title)?;
        validate_text("Layered scenario source", &self.source)?;
        if !self.unit.is_currency() {
            return Err(invalid(
                "Layered clearing requires a supported currency in whole units.",
            ));
        }
        if self.endowments.is_empty() || self.layers.is_empty() {
            return Err(invalid(
                "Declare institutions with explicit endowments and at least one liability layer.",
            ));
        }

        let mut institutions = BTreeSet::new();
        for row in &mut self.endowments {
            validate_id("Institution ID", &row.institution)?;
            validate_amount("Endowment", row.amount)?;
            if !institutions.insert(row.institution.as_str()) {
                return Err(invalid(format!(
                    "Duplicate endowment for {}.",
                    row.institution
                )));
            }
            row.amount = normalized_float(row.amount);
        }
        let mut layer_ids = BTreeSet::new();
        for layer in &mut self.layers {
            validate_id("Layer ID", &layer.id)?;
            if !layer_ids.insert(layer.id.as_str()) {
                return Err(invalid(format!("Duplicate layer {}.", layer.id)));
            }
            let mut pairs = BTreeSet::new();
            for edge in &mut layer.liabilities {
                validate_amount("Liability", edge.amount)?;
                edge.amount = normalized_float(edge.amount);
                if edge.debtor == edge.creditor
                    || !institutions.contains(edge.debtor.as_str())
                    || !institutions.contains(edge.creditor.as_str())
                {
                    return Err(invalid(format!(
                        "Invalid debtor or creditor in layer {}.",
                        layer.id
                    )));
                }
                if !pairs.insert(edge.key()) {
                    return Err(invalid(format!(
                        "Duplicate liability in layer {}.",
                        layer.id
                    )));
                }
            }
            layer
                .liabilities
                .sort_unstable_by(|a, b| a.key().cmp(&b.key()));
        }
        self.endowments
            .sort_unstable_by(|a, b| a.institution.cmp(&b.institution));
        self.layers
            .sort_unstable_by(|a, b| (a.seniority, &a.id).cmp(&(b.seniority, &b.id)));
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DefaultCause {
    Insolvency,
    Illiquidity,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ResultSummary {
    pub institutions: Vec<InstitutionResult>,
    pub layers: Vec<LayerResult>,
    pub converged: bool,
    pub iterations: u32,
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
    pub first_default_iteration: Option<u32>,
    pub default_cause: Option<DefaultCause>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LayerResult {
    pub id: String,
    pub seniority: u32,
    pub payments: Vec<LayerPayment>,
    pub liabilities: Vec<LiabilityResult>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LayerPayment {
    pub institution: String,
    pub nominal: f64,
    pub paid: f64,
    pub residual: f64,
    pub tolerance: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LiabilityResult {
    pub debtor: String,
    pub creditor: String,
    pub nominal: f64,
    pub paid: f64,
    pub loss: f64,
}

struct IndexedLiability {
    debtor_slot: usize,
    creditor: usize,
    amount: f64,
}

struct SeniorityGroup {
    layers: Range<usize>,
    nominal: Vec<f64>,
}

pub(crate) struct ClearingModel {
    count: usize,
    nominal: Vec<f64>,
    total_owed: Vec<f64>,
    claims: Vec<f64>,
    external_assets: Vec<f64>,
    edges: Vec<IndexedLiability>,
    groups: Vec<SeniorityGroup>,
}

impl ClearingModel {
    pub(crate) fn new(input: &LayeredInput) -> Result<Self> {
        let count = input.endowments.len();
        let max_slots = count
            .checked_mul(input.layers.len())
            .filter(|slots| *slots <= MAX_SLOTS)
            .ok_or_else(|| invalid("The scenario exceeds one million institution-layer pairs."))?;
        let indices: BTreeMap<_, _> = input
            .endowments
            .iter()
            .enumerate()
            .map(|(i, row)| (row.institution.as_str(), i))
            .collect();
        let external_assets: Vec<_> = input.endowments.iter().map(|row| row.amount).collect();
        let mut nominal = vec![0.0; max_slots];
        let mut total_owed = vec![0.0; count];
        let mut claims = vec![0.0; count];
        let mut edges = Vec::new();
        for (layer, config) in input.layers.iter().enumerate() {
            for edge in &config.liabilities {
                let debtor = indices[edge.debtor.as_str()];
                let creditor = indices[edge.creditor.as_str()];
                let slot = layer * count + debtor;
                nominal[slot] += edge.amount;
                claims[creditor] += edge.amount;
                edges.push(IndexedLiability {
                    debtor_slot: slot,
                    creditor,
                    amount: edge.amount,
                });
            }
        }
        for layer in nominal.chunks_exact(count) {
            for (total, part) in total_owed.iter_mut().zip(layer) {
                *total += part;
            }
        }
        if !total_owed.iter().sum::<f64>().is_finite()
            || claims
                .iter()
                .zip(&external_assets)
                .any(|(claims, cash)| !(claims + cash).is_finite())
        {
            return Err(invalid("Layered totals exceed the solver's numeric range."));
        }

        let mut first = 0;
        let mut groups = Vec::new();
        for group in input.layers.chunk_by(|a, b| a.seniority == b.seniority) {
            let layers = first..first + group.len();
            let mut group_nominal = vec![0.0; count];
            for layer in layers.clone() {
                for (sum, part) in group_nominal
                    .iter_mut()
                    .zip(&nominal[layer * count..(layer + 1) * count])
                {
                    *sum += part;
                }
            }
            first = layers.end;
            groups.push(SeniorityGroup {
                layers,
                nominal: group_nominal,
            });
        }

        Ok(Self {
            count,
            nominal,
            total_owed,
            claims,
            external_assets,
            edges,
            groups,
        })
    }

    fn map(&self, payments: &[f64], receipts: &mut [f64], next: &mut [f64]) {
        receipts.fill(0.0);
        for edge in &self.edges {
            if edge.amount > 0.0 {
                receipts[edge.creditor] +=
                    edge.amount * (payments[edge.debtor_slot] / self.nominal[edge.debtor_slot]);
            }
        }

        for (institution, (&assets, &received)) in
            self.external_assets.iter().zip(receipts.iter()).enumerate()
        {
            let mut remaining = assets + received;
            for group in &self.groups {
                let nominal = group.nominal[institution];
                let paid = nominal.min(remaining);
                let fraction = if nominal > 0.0 { paid / nominal } else { 0.0 };
                for layer in group.layers.clone() {
                    let slot = layer * self.count + institution;
                    next[slot] = self.nominal[slot] * fraction;
                }
                remaining -= paid;
            }
        }
    }

    pub(crate) fn nominal_by_institution(&self) -> &[f64] {
        &self.total_owed
    }

    pub(crate) fn set_external_assets(&mut self, assets: &[f64]) -> Result<()> {
        if assets.len() != self.count
            || assets
                .iter()
                .zip(&self.claims)
                .any(|(cash, claims)| *cash < 0.0 || !(*cash + claims).is_finite())
        {
            return Err(invalid(
                "The updated external assets exceed the clearing model's numeric range.",
            ));
        }
        self.external_assets.copy_from_slice(assets);
        Ok(())
    }

    pub(crate) fn clear(
        &self,
        input: &LayeredInput,
        settings: &Settings,
        include_layers: bool,
    ) -> ResultSummary {
        let mut payments = self.nominal.clone();
        let mut next = vec![0.0; payments.len()];
        let mut receipts = vec![0.0; self.count];
        let mut paid_by_institution = vec![0.0; self.count];
        let mut first_defaults = vec![None; self.count];
        let mut iterations = 0;

        self.map(&payments, &mut receipts, &mut next);
        while iterations < settings.max_iterations {
            iterations += 1;
            let settled = self.within_tolerance(&payments, &next, settings);
            std::mem::swap(&mut payments, &mut next);
            paid_by_institution.fill(0.0);
            for layer in payments.chunks_exact(self.count) {
                for (total, payment) in paid_by_institution.iter_mut().zip(layer) {
                    *total += payment;
                }
            }
            for (i, first_default) in first_defaults.iter_mut().enumerate() {
                if self.total_owed[i] - paid_by_institution[i]
                    > settings.tolerance(self.total_owed[i])
                {
                    first_default.get_or_insert(iterations);
                }
            }
            self.map(&payments, &mut receipts, &mut next);
            if settled && self.within_tolerance(&payments, &next, settings) {
                break;
            }
        }

        let institutions: Vec<_> = input
            .endowments
            .iter()
            .enumerate()
            .map(|(i, row)| {
                let nominal = self.total_owed[i];
                let shortfall = (nominal - paid_by_institution[i]).max(0.0);
                let tolerance = settings.tolerance(nominal);
                let default_cause = if shortfall <= tolerance {
                    None
                } else if self.external_assets[i] + self.claims[i] < nominal - tolerance {
                    Some(DefaultCause::Insolvency)
                } else {
                    Some(DefaultCause::Illiquidity)
                };
                InstitutionResult {
                    institution: row.institution.clone(),
                    endowment: self.external_assets[i],
                    nominal,
                    paid: paid_by_institution[i],
                    received: receipts[i],
                    shortfall,
                    creditor_loss: (self.claims[i] - receipts[i]).max(0.0),
                    first_default_iteration: default_cause.and(first_defaults[i]),
                    default_cause,
                }
            })
            .collect();

        let layers = if include_layers {
            let mut indexed = self.edges.iter();
            input
                .layers
                .iter()
                .enumerate()
                .map(|(layer_index, layer)| {
                    let offset = layer_index * self.count;
                    let payments_by_institution = input
                        .endowments
                        .iter()
                        .enumerate()
                        .map(|(i, row)| {
                            let slot = offset + i;
                            LayerPayment {
                                institution: row.institution.clone(),
                                nominal: self.nominal[slot],
                                paid: payments[slot],
                                residual: (payments[slot] - next[slot]).abs(),
                                tolerance: settings.tolerance(self.nominal[slot]),
                            }
                        })
                        .collect();
                    let liabilities = layer
                        .liabilities
                        .iter()
                        .zip(indexed.by_ref())
                        .map(|(edge, index)| {
                            let paid = if edge.amount > 0.0 {
                                edge.amount
                                    * (payments[index.debtor_slot]
                                        / self.nominal[index.debtor_slot])
                            } else {
                                0.0
                            };
                            LiabilityResult {
                                debtor: edge.debtor.clone(),
                                creditor: edge.creditor.clone(),
                                nominal: edge.amount,
                                paid,
                                loss: edge.amount - paid,
                            }
                        })
                        .collect();
                    LayerResult {
                        id: layer.id.clone(),
                        seniority: layer.seniority,
                        payments: payments_by_institution,
                        liabilities,
                    }
                })
                .collect()
        } else {
            Vec::new()
        };

        ResultSummary {
            converged: self.within_tolerance(&payments, &next, settings),
            iterations,
            residual_max_abs: payments
                .iter()
                .zip(&next)
                .map(|(a, b)| (a - b).abs())
                .fold(0.0, f64::max),
            total_nominal: self.total_owed.iter().sum(),
            total_paid: paid_by_institution.iter().sum(),
            total_shortfall: institutions.iter().map(|row| row.shortfall).sum(),
            institutions,
            layers,
        }
    }

    fn within_tolerance(&self, left: &[f64], right: &[f64], settings: &Settings) -> bool {
        left.iter()
            .zip(right)
            .zip(&self.nominal)
            .all(|((a, b), nominal)| (a - b).abs() <= settings.tolerance(*nominal))
    }
}
