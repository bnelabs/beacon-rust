use std::collections::BTreeMap;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::layered::{ClearingModel, LayeredInput, ResultSummary, Settings as ClearingSettings};
use crate::model::{validate_amount, validate_id, validate_text};
use crate::regulatory_factors::Ledger;
use crate::{DataKind, Result, Unit, digest, invalid};

const VERSION: u32 = 1;
const SOLVER: &str = "balance-sheet-stress-v1";
const MIN_LCR: f64 = 1.0;
const MIN_NSFR: f64 = 1.0;
const MIN_LEVERAGE: f64 = 0.03;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RuleEdition {
    Beacon624,
    BcbsCovered2026,
}

impl RuleEdition {
    pub fn label(self) -> &'static str {
        match self {
            Self::Beacon624 => "BEACON 6.2.4 historical factors",
            Self::BcbsCovered2026 => "Basel Framework · covered factors, November 2026",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Inputs {
    pub schema_version: u32,
    pub title: String,
    pub source: String,
    pub data_kind: DataKind,
    pub as_of: DateTime<Utc>,
    pub unit: Unit,
    pub rule_edition: RuleEdition,
    pub price_decline: Option<f64>,
    pub clearing: Option<LayeredInput>,
    pub institutions: Vec<Institution>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Institution {
    pub id: String,
    pub price_sensitive_assets: f64,
    pub liquidity: LiquidityBook,
    pub funding: FundingBook,
    pub leverage: LeverageBook,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LiquidityBook {
    pub hqla: Hqla,
    pub outflows: Vec<Bucket>,
    pub inflows: Vec<Bucket>,
    pub no_hqla_unwind_required: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Hqla {
    pub level1: f64,
    pub level2a: f64,
    pub level2b_other: f64,
    #[serde(default)]
    pub level2b_rmbs: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FundingBook {
    pub available: Vec<Bucket>,
    pub required: Vec<Bucket>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LeverageBook {
    pub tier1_capital: f64,
    pub on_balance_sheet_assets: f64,
    pub derivative_exposure: f64,
    #[serde(default)]
    pub securities_financing_exposure: f64,
    pub off_balance_sheet: Vec<Bucket>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Bucket {
    pub category: String,
    pub amount: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Run {
    pub schema_version: u32,
    pub solver_version: String,
    pub input_digest: String,
    pub scenario_digest: String,
    pub inputs: Inputs,
    pub settings: ClearingSettings,
    pub clearing: Option<ResultSummary>,
    pub results: Vec<InstitutionResult>,
}

impl Inputs {
    pub fn example() -> Result<Self> {
        Ok(serde_json::from_slice(include_bytes!(
            "../../../fixtures/regulatory/scenario.json"
        ))?)
    }

    fn normalize(&mut self) -> Result<()> {
        if self.schema_version != VERSION || !self.unit.is_currency() {
            return Err(invalid(
                "Use balance sheet schema 1 and a supported currency.",
            ));
        }
        validate_text("Scenario title", &self.title)?;
        validate_text("Scenario source", &self.source)?;
        if self
            .price_decline
            .is_some_and(|decline| !(0.0..=1.0).contains(&decline))
        {
            return Err(invalid("The price decline must be a fraction in [0, 1]."));
        }
        if let Some(network) = self.clearing.as_mut() {
            network.normalize()?;
            if network.unit != self.unit || network.as_of != self.as_of {
                return Err(invalid(
                    "Clearing and balance sheets must declare the same currency and as-of timestamp.",
                ));
            }
        }
        self.institutions.sort_unstable_by(|a, b| a.id.cmp(&b.id));
        if self.institutions.is_empty() || self.institutions.windows(2).any(|p| p[0].id == p[1].id)
        {
            return Err(invalid(
                "Declare at least one balance sheet with unique institution IDs.",
            ));
        }
        for institution in &mut self.institutions {
            institution.normalize(self.rule_edition)?;
        }
        Ok(())
    }
}

impl Run {
    pub fn new(mut inputs: Inputs, settings: ClearingSettings) -> Result<Self> {
        settings.validate()?;
        inputs.normalize()?;
        let clearing = inputs
            .clearing
            .as_ref()
            .map(|network| {
                let result = ClearingModel::new(network)?.clear(network, &settings, false);
                if !result.converged {
                    return Err(invalid("Balance sheet stress requires converged clearing."));
                }
                Ok(result)
            })
            .transpose()?;
        let mut losses = BTreeMap::new();
        if let Some(result) = &clearing {
            for row in &result.institutions {
                validate_amount("Creditor loss", row.creditor_loss)?;
                losses.insert(row.institution.as_str(), row.creditor_loss);
            }
        }
        let results = inputs
            .institutions
            .iter()
            .map(|institution| {
                institution.stress(
                    inputs.rule_edition,
                    losses.get(institution.id.as_str()).copied(),
                    inputs.price_decline,
                )
            })
            .collect::<Result<_>>()?;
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
            results,
        })
    }

    pub fn replay(self) -> Result<Self> {
        if self.schema_version != VERSION || self.solver_version != SOLVER {
            return Err(invalid(
                "Unsupported balance sheet result schema or solver version.",
            ));
        }
        let recomputed = Self::new(self.inputs.clone(), self.settings.clone())?;
        if self != recomputed {
            return Err(invalid(
                "The balance sheet replay differs from the exported inputs or result.",
            ));
        }
        Ok(recomputed)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InstitutionResult {
    pub institution: String,
    pub creditor_loss: Option<f64>,
    pub price_loss: Option<f64>,
    pub total_applied_loss: f64,
    pub capital_exhausted: bool,
    pub loss_beyond_hqla: f64,
    pub loss_beyond_modeled_rsf_assets: f64,
    pub before: Ratios,
    pub after: Ratios,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Ratios {
    pub lcr: Ratio,
    pub nsfr: Ratio,
    pub leverage: Ratio,
    pub liquidity: LiquidityEvidence,
    pub available_funding: Vec<Contribution>,
    pub required_funding: Vec<Contribution>,
    pub off_balance_sheet: Vec<Contribution>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LiquidityEvidence {
    pub hqla_after_haircuts: f64,
    pub excluded_level2b: f64,
    pub excluded_for_aggregate_cap: f64,
    pub recognized_inflows: f64,
    pub outflows: Vec<Contribution>,
    pub inflows: Vec<Contribution>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Contribution {
    pub category: String,
    pub amount: f64,
    pub factor: f64,
    pub weighted: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Ratio {
    pub numerator: f64,
    pub denominator: f64,
    pub value: Option<f64>,
    pub threshold: f64,
    pub status: Threshold,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Threshold {
    MeetsThreshold,
    BelowThreshold,
    Unavailable,
}

impl Institution {
    fn normalize(&mut self, edition: RuleEdition) -> Result<()> {
        validate_id("Institution ID", &self.id)?;
        let leverage = &self.leverage;
        for (name, amount) in [
            ("Tier 1 capital", leverage.tier1_capital),
            ("On-balance-sheet assets", leverage.on_balance_sheet_assets),
            ("Derivative exposure", leverage.derivative_exposure),
            (
                "Securities financing exposure",
                leverage.securities_financing_exposure,
            ),
            ("Price-sensitive assets", self.price_sensitive_assets),
        ] {
            validate_amount(name, amount)?;
        }
        for amount in self.liquidity.hqla.values() {
            validate_amount("High-quality liquid assets", amount)?;
        }
        let total_hqla: f64 = self.liquidity.hqla.values().into_iter().sum();
        if leverage.tier1_capital > leverage.on_balance_sheet_assets
            || self.price_sensitive_assets > leverage.on_balance_sheet_assets
            || !total_hqla.is_finite()
        {
            return Err(invalid(
                "Capital and price-sensitive assets must fit the declared balance sheet.",
            ));
        }
        match edition {
            RuleEdition::Beacon624 => {
                if self.liquidity.hqla.level2b_rmbs > 0.0
                    || leverage.securities_financing_exposure > 0.0
                {
                    return Err(invalid(
                        "The historical factor edition does not support separate RMBS or financing exposures.",
                    ));
                }
            }
            RuleEdition::BcbsCovered2026 => {
                if self.liquidity.no_hqla_unwind_required != Some(true) {
                    return Err(invalid(
                        "The covered LCR requires a declaration that HQLA stock needs no 30-day secured-transaction unwind.",
                    ));
                }
                let modeled_assets = total_hqla + self.price_sensitive_assets;
                let rounding = leverage.on_balance_sheet_assets * 8.0 * f64::EPSILON;
                if !modeled_assets.is_finite()
                    || modeled_assets - leverage.on_balance_sheet_assets > rounding
                {
                    return Err(invalid(
                        "HQLA and non-HQLA price-sensitive assets must fit the declared balance sheet.",
                    ));
                }
            }
        }
        for (buckets, ledger) in [
            (&mut self.liquidity.outflows, Ledger::Outflows),
            (&mut self.liquidity.inflows, Ledger::Inflows),
            (&mut self.funding.available, Ledger::AvailableFunding),
            (&mut self.funding.required, Ledger::RequiredFunding),
            (
                &mut self.leverage.off_balance_sheet,
                Ledger::OffBalanceSheet,
            ),
        ] {
            buckets.sort_unstable_by(|a, b| a.category.cmp(&b.category));
            if buckets.windows(2).any(|p| p[0].category == p[1].category) {
                return Err(invalid(format!(
                    "Duplicate category in {}.",
                    ledger.label()
                )));
            }
            for row in buckets {
                validate_amount(ledger.label(), row.amount)?;
                if ledger.factor(edition, &row.category).is_none() {
                    return Err(invalid(format!(
                        "Unsupported {} category {:?} for {}.",
                        ledger.label(),
                        row.category,
                        edition.label()
                    )));
                }
            }
        }
        Ok(())
    }

    fn stress(
        &self,
        edition: RuleEdition,
        creditor_loss: Option<f64>,
        price_decline: Option<f64>,
    ) -> Result<InstitutionResult> {
        let price_loss = price_decline.map(|decline| self.price_sensitive_assets * decline);
        let total = creditor_loss.unwrap_or_default() + price_loss.unwrap_or_default();
        validate_amount("Total applied loss", total)?;
        let before = self.ratios(edition, 0.0)?.0;
        let (after, loss_beyond_hqla, loss_beyond_modeled_rsf_assets) =
            self.ratios(edition, total)?;
        Ok(InstitutionResult {
            institution: self.id.clone(),
            creditor_loss,
            price_loss,
            total_applied_loss: total,
            capital_exhausted: total > 0.0 && after.leverage.numerator == 0.0,
            loss_beyond_hqla,
            loss_beyond_modeled_rsf_assets,
            before,
            after,
        })
    }

    fn ratios(&self, edition: RuleEdition, loss: f64) -> Result<(Ratios, f64, f64)> {
        let mut hqla = self.liquidity.hqla.values();
        let mut loss_beyond_hqla = loss;
        for amount in &mut hqla {
            reduce(amount, &mut loss_beyond_hqla);
        }
        let [level1, level2a, level2b_rmbs, level2b_other] = hqla;
        let level2a = level2a * 0.85;
        let level2b = level2b_rmbs * 0.75 + level2b_other * 0.50;
        let level2b_adjustment = match edition {
            RuleEdition::Beacon624 => 0.0,
            RuleEdition::BcbsCovered2026 => {
                let limit = ((level1 + level2a) * (15.0 / 85.0)).min(level1 * 0.25);
                (level2b - limit).max(0.0)
            }
        };
        let net_level2 = level2a + (level2b - level2b_adjustment);
        let aggregate_limit = level1 * (2.0 / 3.0);
        let included = level1 + net_level2.min(aggregate_limit);
        let inflows = contributions(&self.liquidity.inflows, Ledger::Inflows, edition)?;
        let outflows = contributions(&self.liquidity.outflows, Ledger::Outflows, edition)?;
        let gross_inflows = weighted_total(&inflows);
        let gross_outflows = weighted_total(&outflows);
        validate_amount("Total weighted inflows", gross_inflows)?;
        validate_amount("Total weighted outflows", gross_outflows)?;
        let capped_inflows = gross_inflows.min(gross_outflows * 0.75);
        let lcr = ratio(included, gross_outflows - capped_inflows, MIN_LCR)?;

        let mut available =
            contributions(&self.funding.available, Ledger::AvailableFunding, edition)?;
        let mut required = contributions(&self.funding.required, Ledger::RequiredFunding, edition)?;
        let mut tier1_reduction = loss.min(self.leverage.tier1_capital);
        reduce_bucket(&mut available, "tier1_capital", &mut tier1_reduction);
        let mut loss_beyond_modeled_rsf_assets = loss;
        for category in [
            "cash_and_central_bank_reserves",
            "hqla_level1",
            "hqla_level2a",
            "hqla_level2b",
            "other_assets",
        ] {
            reduce_bucket(&mut required, category, &mut loss_beyond_modeled_rsf_assets);
        }
        let modeled_rsf = weighted_total(&required);
        validate_amount("Modeled required stable funding", modeled_rsf)?;
        let required_total = match edition {
            RuleEdition::Beacon624 => (modeled_rsf - loss_beyond_modeled_rsf_assets).max(0.0),
            RuleEdition::BcbsCovered2026 => modeled_rsf,
        };
        let nsfr = ratio(weighted_total(&available), required_total, MIN_NSFR)?;

        let off_balance_sheet = contributions(
            &self.leverage.off_balance_sheet,
            Ledger::OffBalanceSheet,
            edition,
        )?;
        let gross_exposure = self.leverage.on_balance_sheet_assets
            + self.leverage.derivative_exposure
            + self.leverage.securities_financing_exposure
            + weighted_total(&off_balance_sheet);
        validate_amount("Total leverage exposure", gross_exposure)?;
        let exposure_reduction = match edition {
            RuleEdition::Beacon624 => gross_exposure.min(loss),
            RuleEdition::BcbsCovered2026 => self.leverage.on_balance_sheet_assets.min(loss),
        };
        let leverage = ratio(
            (self.leverage.tier1_capital - loss).max(0.0),
            gross_exposure - exposure_reduction,
            MIN_LEVERAGE,
        )?;
        let liquidity = LiquidityEvidence {
            hqla_after_haircuts: level1 + level2a + level2b,
            excluded_level2b: level2b_adjustment,
            excluded_for_aggregate_cap: (net_level2 - aggregate_limit).max(0.0),
            recognized_inflows: capped_inflows,
            outflows,
            inflows,
        };
        validate_amount(
            "High-quality liquid assets after haircuts",
            liquidity.hqla_after_haircuts,
        )?;
        Ok((
            Ratios {
                lcr,
                nsfr,
                leverage,
                liquidity,
                available_funding: available,
                required_funding: required,
                off_balance_sheet,
            },
            loss_beyond_hqla,
            loss_beyond_modeled_rsf_assets,
        ))
    }
}

impl Hqla {
    fn values(&self) -> [f64; 4] {
        [
            self.level1,
            self.level2a,
            self.level2b_rmbs,
            self.level2b_other,
        ]
    }
}

fn contributions(
    buckets: &[Bucket],
    ledger: Ledger,
    edition: RuleEdition,
) -> Result<Vec<Contribution>> {
    buckets
        .iter()
        .map(|row| {
            let factor = ledger.factor(edition, &row.category).ok_or_else(|| {
                invalid(format!(
                    "Unsupported {} category {:?}.",
                    ledger.label(),
                    row.category
                ))
            })?;
            Ok(Contribution {
                category: row.category.clone(),
                amount: row.amount,
                factor,
                weighted: row.amount * factor,
            })
        })
        .collect()
}

fn weighted_total(rows: &[Contribution]) -> f64 {
    rows.iter().map(|row| row.weighted).sum()
}

fn reduce(amount: &mut f64, unallocated: &mut f64) {
    let reduction = amount.min(*unallocated);
    *amount -= reduction;
    *unallocated -= reduction;
}

fn reduce_bucket(rows: &mut [Contribution], category: &str, unallocated: &mut f64) {
    if let Some(row) = rows.iter_mut().find(|row| row.category == category) {
        reduce(&mut row.amount, unallocated);
        row.weighted = row.amount * row.factor;
    }
}

fn ratio(numerator: f64, denominator: f64, threshold: f64) -> Result<Ratio> {
    validate_amount("Ratio numerator", numerator)?;
    validate_amount("Ratio denominator", denominator)?;
    let value = if denominator > 0.0 {
        let calculated = numerator / denominator;
        validate_amount("Ratio value", calculated)?;
        Some(calculated)
    } else {
        None
    };
    let status = match value {
        Some(value) if value >= threshold => Threshold::MeetsThreshold,
        Some(_) => Threshold::BelowThreshold,
        None => Threshold::Unavailable,
    };
    Ok(Ratio {
        numerator,
        denominator,
        value,
        threshold,
        status,
    })
}
