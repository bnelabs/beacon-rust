use std::collections::BTreeMap;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::fire_sale::Margin;
use crate::layered::{ClearingModel, LayeredInput, ResultSummary, Settings as ClearingSettings};
use crate::model::{validate_amount, validate_id, validate_text};
use crate::{DataKind, Result, Unit, digest, invalid};

const VERSION: u32 = 1;
const SOLVER: &str = "funding-spiral-v1";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Inputs {
    pub schema_version: u32,
    pub driver: Driver,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "kind", deny_unknown_fields)]
pub enum Driver {
    PriceShock {
        title: String,
        source: String,
        as_of: DateTime<Utc>,
        data_kind: DataKind,
        unit: Unit,
        price_change: f64,
        position: Box<Position>,
    },
    ClearingShortfall {
        network: Box<LayeredInput>,
        positions: Vec<Position>,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Position {
    pub institution: String,
    pub asset: String,
    pub initial_price: f64,
    pub units: f64,
    pub capital: f64,
    pub price_impact: f64,
    pub margin: Margin,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Settings {
    pub tolerance: f64,
    pub max_iterations: u32,
    pub clearing: ClearingSettings,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            tolerance: 1e-12,
            max_iterations: 10_000,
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
    pub inputs: Inputs,
    pub settings: Settings,
    pub clearing: Option<ResultSummary>,
    pub holders: Vec<HolderResult>,
}

impl Inputs {
    pub fn example() -> Result<Self> {
        Ok(serde_json::from_slice(include_bytes!(
            "../../../fixtures/funding-spiral/scenario.json"
        ))?)
    }
}

impl Run {
    pub fn new(mut inputs: Inputs, settings: Settings) -> Result<Self> {
        settings.clearing.validate()?;
        if inputs.schema_version != VERSION {
            return Err(invalid("Unsupported funding spiral input schema."));
        }
        if !(0.0 < settings.tolerance && settings.tolerance < 1.0)
            || !(1..=10_000).contains(&settings.max_iterations)
        {
            return Err(invalid(
                "Funding spiral settings require a tolerance between zero and one and a 1–10,000 iteration cap.",
            ));
        }
        let (clearing, holders) = match &mut inputs.driver {
            Driver::PriceShock {
                title,
                source,
                unit,
                price_change,
                position,
                ..
            } => {
                validate_text("Scenario title", title)?;
                validate_text("Scenario source", source)?;
                if !unit.is_currency() || !price_change.is_finite() {
                    return Err(invalid(
                        "A funding price shock requires a supported currency and a finite price change.",
                    ));
                }
                if *price_change == 0.0 {
                    *price_change = 0.0;
                }
                position.validate()?;
                (None, vec![position.solve(*price_change, None, &settings)?])
            }
            Driver::ClearingShortfall { network, positions } => {
                network.normalize()?;
                if positions.is_empty() || positions.len() > network.endowments.len() {
                    return Err(invalid(
                        "Declare at least one funding position in the network.",
                    ));
                }
                positions.sort_unstable_by(|a, b| a.institution.cmp(&b.institution));
                if positions
                    .windows(2)
                    .any(|p| p[0].institution == p[1].institution)
                {
                    return Err(invalid("Declare at most one position per institution."));
                }
                let clearing =
                    ClearingModel::new(network)?.clear(network, &settings.clearing, false);
                if !clearing.converged {
                    return Err(invalid(
                        "Funding shocks require converged clearing shortfalls.",
                    ));
                }
                let shortfalls: BTreeMap<_, _> = clearing
                    .institutions
                    .iter()
                    .map(|row| (row.institution.as_str(), row.shortfall))
                    .collect();
                for row in &clearing.institutions {
                    if row.default_cause.is_some()
                        && positions
                            .binary_search_by(|p| p.institution.cmp(&row.institution))
                            .is_err()
                    {
                        return Err(invalid(format!(
                            "The defaulting institution {} needs a funding position.",
                            row.institution
                        )));
                    }
                }
                let holders = positions
                    .iter()
                    .map(|position| {
                        let shortfall =
                            *shortfalls
                                .get(position.institution.as_str())
                                .ok_or_else(|| {
                                    invalid(format!(
                                        "{} is outside the clearing network.",
                                        position.institution
                                    ))
                                })?;
                        position.validate()?;
                        let shock = if shortfall == 0.0 || position.price_impact == 0.0 {
                            0.0
                        } else {
                            -position.price_impact * (shortfall / position.initial_price)
                        };
                        position.solve(shock, Some(shortfall), &settings)
                    })
                    .collect::<Result<_>>()?;
                (Some(clearing), holders)
            }
        };
        let input_digest = digest(&inputs)?;
        let scenario_digest = digest(&(SOLVER, &input_digest, &settings))?;
        Ok(Self {
            schema_version: VERSION,
            solver_version: SOLVER.into(),
            input_digest,
            scenario_digest,
            inputs,
            settings,
            clearing,
            holders,
        })
    }

    pub fn replay(self) -> Result<Self> {
        if self.schema_version != VERSION || self.solver_version != SOLVER {
            return Err(invalid(
                "Unsupported funding spiral result schema or solver version.",
            ));
        }
        let recomputed = Self::new(self.inputs.clone(), self.settings.clone())?;
        if self != recomputed {
            return Err(invalid(
                "The funding spiral replay differs from the exported inputs or result.",
            ));
        }
        Ok(recomputed)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HolderResult {
    pub institution: String,
    pub asset: String,
    pub shortfall: Option<f64>,
    pub initial_price_change: f64,
    pub fixed_margin: Settlement,
    pub with_margin_feedback: Settlement,
    pub amplification: Option<Amplification>,
    pub small_shock_impact_limit: Option<f64>,
    pub small_shock_headroom: Option<f64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    Equilibrium,
    CapitalExhausted,
    NonPositivePrice,
    IterationLimit,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Settlement {
    pub outcome: Outcome,
    pub iterations: u32,
    pub price: f64,
    pub price_change: f64,
    pub capital: f64,
    pub retained_units: f64,
    pub margin: f64,
    pub position_residual: f64,
    pub price_residual: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Amplification {
    pub baseline: f64,
    pub loss_component: f64,
    pub margin_component: f64,
    pub total: f64,
}

impl Position {
    fn validate(&self) -> Result<()> {
        validate_id("Institution ID", &self.institution)?;
        validate_id("Asset ID", &self.asset)?;
        validate_amount("Initial capital", self.capital)?;
        validate_amount("Position units", self.units)?;
        validate_amount("Price impact", self.price_impact)?;
        self.margin.validate()?;
        if !(self.initial_price.is_finite() && self.initial_price > 0.0) {
            return Err(invalid(
                "A funding position needs a finite positive initial price.",
            ));
        }
        let value = self.initial_price * self.units;
        if !value.is_finite() || self.capital + 1e-9 < self.margin.initial * value {
            return Err(invalid(
                "The initial position exceeds the funding capacity.",
            ));
        }
        Ok(())
    }

    fn solve(
        &self,
        shock: f64,
        shortfall: Option<f64>,
        settings: &Settings,
    ) -> Result<HolderResult> {
        let fixed_margin = self.settle(shock, false, settings)?;
        let with_margin_feedback = self.settle(shock, true, settings)?;
        let mut amplification = None;
        if fixed_margin.outcome == Outcome::Equilibrium
            && with_margin_feedback.outcome == Outcome::Equilibrium
        {
            let (fixed, total) = if shock == 0.0 {
                (1.0, 1.0)
            } else {
                (
                    fixed_margin.price_change / shock,
                    with_margin_feedback.price_change / shock,
                )
            };
            if !fixed.is_finite() || !total.is_finite() || !(total - fixed).is_finite() {
                return Err(invalid("Funding amplification exceeds the numeric range."));
            }
            amplification = Some(Amplification {
                baseline: 1.0,
                loss_component: fixed - 1.0,
                margin_component: total - fixed,
                total,
            });
        }
        let leveraged_units = self.units * (1.0 - self.margin.initial);
        let (small_shock_impact_limit, small_shock_headroom) = if leveraged_units > 0.0 {
            let limit = self.margin.initial * self.initial_price / leveraged_units;
            let headroom = 1.0 - self.price_impact / limit;
            if limit <= 0.0 || !limit.is_finite() || !headroom.is_finite() {
                return Err(invalid(
                    "The small-shock stability calculation exceeds the numeric range.",
                ));
            }
            (Some(limit), Some(headroom))
        } else {
            (None, None)
        };
        Ok(HolderResult {
            institution: self.institution.clone(),
            asset: self.asset.clone(),
            shortfall,
            initial_price_change: shock,
            fixed_margin,
            with_margin_feedback,
            amplification,
            small_shock_impact_limit,
            small_shock_headroom,
        })
    }

    fn settle(&self, shock: f64, margin_feedback: bool, settings: &Settings) -> Result<Settlement> {
        let mut retained_units = self.units;
        let mut iterations = 0;
        loop {
            iterations += 1;
            let price_change = shock - self.price_impact * (self.units - retained_units);
            let price = self.initial_price + price_change;
            let capital = self.capital + self.units * price_change;
            if !price.is_finite() || !capital.is_finite() {
                return Err(invalid(
                    "Funding price or capital exceeds the numeric range.",
                ));
            }
            let margin = if margin_feedback {
                self.margin.after_mark(price_change, self.initial_price)?
            } else {
                self.margin.initial
            };
            let failure = if price <= 0.0 {
                Some(Outcome::NonPositivePrice)
            } else if capital <= 0.0 && self.units > 0.0 {
                Some(Outcome::CapitalExhausted)
            } else {
                None
            };
            let next = if failure.is_some() || self.units == 0.0 {
                0.0
            } else {
                self.units.min(capital / (margin * price))
            };
            let position_residual = (next - retained_units).abs();
            let price_residual = self.price_impact * position_residual;
            if !price_residual.is_finite() {
                return Err(invalid(
                    "Funding fixed-point residual exceeds the numeric range.",
                ));
            }
            let stable = position_residual <= settings.tolerance * retained_units.max(1.0)
                && price_residual <= settings.tolerance * price_change.abs().max(1.0);
            let outcome = match failure {
                Some(state) if retained_units == 0.0 || iterations == settings.max_iterations => {
                    state
                }
                None if stable => Outcome::Equilibrium,
                _ if iterations == settings.max_iterations => Outcome::IterationLimit,
                _ => {
                    retained_units = next;
                    continue;
                }
            };
            return Ok(Settlement {
                outcome,
                iterations,
                price,
                price_change,
                capital,
                retained_units,
                margin,
                position_residual,
                price_residual,
            });
        }
    }
}
