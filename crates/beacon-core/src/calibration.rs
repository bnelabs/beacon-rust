use std::collections::BTreeMap;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::fire_sale;
use crate::ingest::normalized_float;
use crate::model::{validate_id, validate_text};
use crate::{DataKind, Result, Unit, digest, invalid};

const VERSION: u32 = 1;
pub const METHOD: &str = "bounded-huber-linear-price-impact-v1";
const MAX_RECORDS: usize = 4_000;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Input {
    pub schema_version: u32,
    pub data_kind: DataKind,
    pub asset_id: String,
    pub currency: Unit,
    pub reference_source: String,
    pub fit_through: DateTime<Utc>,
    pub evaluate_through: DateTime<Utc>,
    pub noise_allowance: f64,
    pub sales: Vec<Sale>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Sale {
    pub occurred_at: DateTime<Utc>,
    pub known_at: DateTime<Utc>,
    pub units_sold: f64,
    pub reference_price: f64,
    pub observed_price: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Report {
    pub schema_version: u32,
    pub method: String,
    pub input_sha256: String,
    pub input: Input,
    pub fit_events: usize,
    pub check_events: usize,
    pub records_after_fit_receipt: usize,
    pub records_after_evaluation_receipt: usize,
    pub largest_fitted_sale: f64,
    pub robust_fit: Measures,
    pub least_squares: Measures,
    pub no_impact: Measures,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Measures {
    pub price_impact: f64,
    pub fit_mean_absolute_error: f64,
    pub check_mean_absolute_error: f64,
    pub nonpositive_check_prices: usize,
}

impl Input {
    pub fn example() -> Result<Self> {
        Ok(serde_json::from_slice(include_bytes!(
            "../../../fixtures/fire-sale/calibration.json"
        ))?)
    }

    fn validate(&self) -> Result<()> {
        validate_id("Asset ID", &self.asset_id)?;
        validate_text("Source of the reference price", &self.reference_source)?;
        if self.schema_version != VERSION
            || !self.currency.is_currency()
            || self.fit_through >= self.evaluate_through
            || !strictly_positive(self.noise_allowance)
            || self.sales.len() > MAX_RECORDS
        {
            return Err(invalid(
                "Price-impact fitting needs a valid currency, two ordered cutoffs, a positive noise allowance and at most 4,000 records.",
            ));
        }
        for row in &self.sales {
            if row.occurred_at > row.known_at
                || !strictly_positive(row.units_sold)
                || !strictly_positive(row.reference_price)
                || !strictly_positive(row.observed_price)
            {
                return Err(invalid(
                    "Each sale needs positive units and prices, and a receipt at or after the sale.",
                ));
            }
        }
        Ok(())
    }
}

impl Report {
    pub fn new(mut input: Input) -> Result<Self> {
        input.validate()?;
        input
            .sales
            .sort_unstable_by_key(|row| (row.occurred_at, row.known_at));
        if input.sales.windows(2).any(|pair| {
            (pair[0].occurred_at, pair[0].known_at) == (pair[1].occurred_at, pair[1].known_at)
        }) {
            return Err(invalid(
                "Two price records have the same sale and receipt times.",
            ));
        }
        let mut fit = BTreeMap::new();
        let mut check = BTreeMap::new();
        let mut records_after_fit_receipt = 0;
        let mut records_after_evaluation_receipt = 0;
        for row in &input.sales {
            if row.known_at > input.evaluate_through {
                records_after_evaluation_receipt += 1;
            } else if row.occurred_at > input.fit_through {
                check.insert(row.occurred_at, row);
            } else if row.known_at > input.fit_through {
                records_after_fit_receipt += 1;
            } else {
                fit.insert(row.occurred_at, row);
            }
        }
        if fit.len() < 3 || check.len() < 2 {
            return Err(invalid(
                "Provide at least three sales known by the fitting cutoff and two later sales known by the checking cutoff.",
            ));
        }
        let fit: Vec<_> = fit.into_values().collect();
        let check: Vec<_> = check.into_values().collect();
        let scale = fit.iter().map(|row| row.units_sold).fold(0.0, f64::max);
        let scaled: Vec<_> = fit
            .iter()
            .map(|row| {
                (
                    row.units_sold / scale,
                    row.reference_price - row.observed_price,
                    row.reference_price,
                )
            })
            .collect();
        let ceiling = scaled
            .iter()
            .map(|(units, _, reference)| reference / units)
            .fold(f64::INFINITY, f64::min)
            .next_down();
        let dot: f64 = scaled.iter().map(|(units, drop, _)| units * drop).sum();
        let norm: f64 = scaled.iter().map(|(units, _, _)| units * units).sum();
        if !ceiling.is_finite() || ceiling <= 0.0 || !dot.is_finite() {
            return Err(invalid(
                "The price records exceed the fitting model's numeric range.",
            ));
        }
        let least_squares = (dot / norm).clamp(0.0, ceiling);
        let robust = fit_robust(&scaled, input.noise_allowance, ceiling)?;
        let robust_fit = measures(robust / scale, &fit, &check)?;
        let least_squares = measures(least_squares / scale, &fit, &check)?;
        let no_impact = measures(0.0, &fit, &check)?;
        let input_sha256 = digest(&input)?;
        Ok(Self {
            schema_version: VERSION,
            method: METHOD.to_owned(),
            input_sha256,
            fit_events: fit.len(),
            check_events: check.len(),
            records_after_fit_receipt,
            records_after_evaluation_receipt,
            largest_fitted_sale: scale,
            input,
            robust_fit,
            least_squares,
            no_impact,
        })
    }

    pub fn replay(self) -> Result<Self> {
        self.verify()?;
        Ok(self)
    }

    fn verify(&self) -> Result<()> {
        let replayed = Self::new(self.input.clone())?;
        if replayed != *self {
            return Err(invalid(
                "The saved price-impact fit differs from its replay.",
            ));
        }
        Ok(())
    }

    pub fn apply(self, inputs: &mut fire_sale::Inputs) -> Result<()> {
        let asset = inputs
            .assets
            .iter_mut()
            .find(|asset| asset.id == self.input.asset_id)
            .ok_or_else(|| invalid("The fitted asset is missing from this fire-sale scenario."))?;
        self.verify_for(
            &asset.id,
            inputs.network.unit,
            inputs.network.data_kind,
            self.robust_fit.price_impact,
        )?;
        asset.price_impact = self.robust_fit.price_impact;
        asset.calibration = Some(Box::new(self));
        Ok(())
    }

    pub(crate) fn verify_for(
        &self,
        asset: &str,
        unit: Unit,
        kind: DataKind,
        impact: f64,
    ) -> Result<()> {
        self.verify()?;
        if self.input.asset_id != asset
            || self.input.currency != unit
            || self.input.data_kind != kind
            || self.robust_fit.price_impact != impact
        {
            return Err(invalid(
                "The fitted asset, currency, data type and price impact must match the scenario.",
            ));
        }
        self.check_for_scenario()
    }

    /// Check the fit's later sales before allowing its use in a forced-sale scenario.
    pub fn check_for_scenario(&self) -> Result<()> {
        if self.robust_fit.nonpositive_check_prices > 0 {
            return Err(invalid(
                "The fitted model reached a nonpositive price in the later check.",
            ));
        }
        if self.robust_fit.check_mean_absolute_error > self.no_impact.check_mean_absolute_error {
            return Err(invalid(
                "The fitted impact did worse on later sales than the no-impact comparison.",
            ));
        }
        Ok(())
    }
}

fn fit_robust(data: &[(f64, f64, f64)], allowance: f64, ceiling: f64) -> Result<f64> {
    let gradient = |estimate: f64| -> Result<f64> {
        let gradient: f64 = data
            .iter()
            .map(|(units, drop, _)| units * (units * estimate - drop).clamp(-allowance, allowance))
            .sum();
        if gradient.is_finite() {
            Ok(gradient)
        } else {
            Err(invalid(
                "The noise allowance or training errors exceed the fitting range.",
            ))
        }
    };
    if gradient(0.0)? >= 0.0 {
        return Ok(0.0);
    }
    if gradient(ceiling)? < 0.0 {
        return Ok(ceiling);
    }
    let (mut lower, mut upper) = (0.0_f64, ceiling);
    for _ in 0..128 {
        let middle = lower.midpoint(upper);
        if middle == lower || middle == upper {
            break;
        }
        if gradient(middle)? < 0.0 {
            lower = middle;
        } else {
            upper = middle;
        }
    }
    Ok(upper)
}

fn measures(price_impact: f64, fit: &[&Sale], check: &[&Sale]) -> Result<Measures> {
    let errors = |rows: &[&Sale]| -> Result<(f64, usize)> {
        let mut mean_error = 0.0;
        let mut nonpositive = 0;
        for row in rows {
            let predicted = row.reference_price - row.units_sold * price_impact;
            let error = (predicted - row.observed_price).abs();
            if !error.is_finite() {
                return Err(invalid(
                    "A fitted price or error exceeds the numeric range.",
                ));
            }
            mean_error += error / rows.len() as f64;
            nonpositive += usize::from(predicted <= 0.0);
        }
        Ok((mean_error, nonpositive))
    };
    let (fit_mean_absolute_error, _) = errors(fit)?;
    let (check_mean_absolute_error, nonpositive_check_prices) = errors(check)?;
    Ok(Measures {
        price_impact: normalized_float(price_impact),
        fit_mean_absolute_error,
        check_mean_absolute_error,
        nonpositive_check_prices,
    })
}

fn strictly_positive(value: f64) -> bool {
    value.is_finite() && value > 0.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "measured on the hosted Apple Silicon runner"]
    fn benchmark_bounded_price_fit() {
        let mut input = Input::example().unwrap();
        let start = input.sales[0].occurred_at;
        input.sales = (0..4_000)
            .map(|index| {
                let occurred_at = start + chrono::TimeDelta::seconds(i64::from(index));
                let units_sold = f64::from(index % 48 + 1);
                let extra_drop = if index % 23 == 0 { 9.0 } else { 0.0 };
                Sale {
                    occurred_at,
                    known_at: occurred_at,
                    units_sold,
                    reference_price: 100.0,
                    observed_price: 100.0 - units_sold * 0.25 - extra_drop,
                }
            })
            .collect();
        input.fit_through = input.sales[2_999].known_at;
        input.evaluate_through = input.sales[3_999].known_at;

        let mut elapsed = Vec::new();
        for _ in 0..31 {
            let input = input.clone();
            let start = std::time::Instant::now();
            let fit = std::hint::black_box(Report::new(input).unwrap());
            elapsed.push(start.elapsed());
            assert_eq!((fit.fit_events, fit.check_events), (3_000, 1_000));
            fit.check_for_scenario().unwrap();
        }
        elapsed.sort_unstable();
        println!(
            "4,000 sales, 31 price fits and later checks. Median {:?}, max {:?}.",
            elapsed[elapsed.len() / 2],
            elapsed[elapsed.len() - 1]
        );
    }
}
