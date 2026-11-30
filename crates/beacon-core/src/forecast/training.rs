use std::collections::BTreeMap;

use chrono::{DateTime, Datelike, Months, NaiveDate, Utc};
use serde::{Deserialize, Serialize};

use super::{HISTORY_MONTHS, Observation, PreviousValueFit};
use crate::model::{Cadence, Series, validate_text};
use crate::{Result, Unit, digest, invalid, sha256, valid_sha256};

pub const RECIPE: &str = "monthly-history-previous-value-v1";
const MAX_MONTHS: usize = 1_200;
const MAX_BYTES: usize = 512 * 1024;
const MIN_PAIRS: usize = 48;

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum BlsSeries {
    ConsumerPrices,
    Unemployment,
}

#[derive(Serialize)]
pub struct BlsSource {
    pub id: BlsSeries,
    pub title: &'static str,
    pub request_url: String,
    pub source_url: String,
}

impl BlsSeries {
    pub const ALL: [Self; 2] = [Self::ConsumerPrices, Self::Unemployment];

    fn code(self) -> &'static str {
        match self {
            Self::ConsumerPrices => "CUUR0000SA0",
            Self::Unemployment => "LNS14000000",
        }
    }

    pub fn source(self, through: i32) -> BlsSource {
        let code = self.code();
        BlsSource {
            id: self,
            title: match self {
                Self::ConsumerPrices => "US consumer prices (BLS)",
                Self::Unemployment => "US unemployment rate (BLS)",
            },
            request_url: format!(
                "https://api.bls.gov/publicAPI/v2/timeseries/data/{code}?startyear={}&endyear={through}",
                through - 9,
            ),
            source_url: format!("https://data.bls.gov/timeseries/{code}"),
        }
    }

    fn unit(self) -> Unit {
        match self {
            Self::ConsumerPrices => Unit::Index1982To1984,
            Self::Unemployment => Unit::Percent,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Input {
    schema_version: u32,
    series: Series,
    source_sha256: String,
    collected_at: DateTime<Utc>,
    observations: Vec<Observation>,
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Collection {
    Bls {
        id: BlsSeries,
    },
    Csv {
        name: String,
        unit: Unit,
        source: String,
    },
}

#[derive(Deserialize)]
struct BlsResponse {
    status: String,
    message: Vec<String>,
    #[serde(rename = "Results")]
    results: BlsResults,
}

#[derive(Deserialize)]
struct BlsResults {
    series: Vec<BlsData>,
}

#[derive(Deserialize)]
struct BlsData {
    #[serde(rename = "seriesID")]
    id: String,
    data: Vec<BlsValue>,
}

#[derive(Deserialize)]
struct BlsValue {
    year: String,
    period: String,
    value: String,
}

pub fn collect(choice: Collection, raw: &[u8], collected_at: DateTime<Utc>) -> Result<Input> {
    if raw.is_empty() || raw.len() > MAX_BYTES {
        return Err(invalid("Choose a nonempty source file under 512 KiB."));
    }
    let (series, observations) = match choice {
        Collection::Bls { id } => from_bls(id, raw, collected_at.year())?,
        Collection::Csv { name, unit, source } => {
            let observations = from_csv(raw)?;
            let series = Series {
                provider: "User-provided CSV".into(),
                series_key: name,
                unit,
                cadence: Cadence::Monthly,
                source,
                terms: "User-provided data".into(),
            };
            (series, observations)
        }
    };
    let mut input = Input {
        schema_version: 1,
        series,
        source_sha256: sha256(raw),
        collected_at,
        observations,
    };
    input.normalize()?;
    Ok(input)
}

fn from_bls(id: BlsSeries, raw: &[u8], through: i32) -> Result<(Series, Vec<Observation>)> {
    let response: BlsResponse = serde_json::from_slice(raw)
        .map_err(|_| invalid("The BLS response could not be read. Try collecting again later."))?;
    if response.status != "REQUEST_SUCCEEDED" || !response.message.is_empty() {
        return Err(invalid("BLS could not return the full requested history."));
    }
    let [data] = response.results.series.as_slice() else {
        return Err(invalid("BLS returned an unexpected number of series."));
    };
    if data.id != id.code() {
        return Err(invalid(
            "BLS returned a different series from the one requested.",
        ));
    }
    let observations = data
        .data
        .iter()
        .map(|row| {
            let month_text = row
                .period
                .strip_prefix('M')
                .ok_or_else(|| invalid("BLS returned an invalid period."))?;
            let month = parse_month(&format!("{}-{month_text}", row.year))?;
            if !(through - 9..=through).contains(&month.year()) {
                return Err(invalid("BLS returned a year outside the request."));
            }
            let value = parse_value(if row.value == "-" { "" } else { &row.value })?;
            let within_units = value.is_none_or(|value| match id {
                BlsSeries::ConsumerPrices => value > 0.0,
                BlsSeries::Unemployment => (0.0..=100.0).contains(&value),
            });
            if !within_units {
                return Err(invalid(
                    "A BLS value is outside the series' published units.",
                ));
            }
            Ok(Observation { month, value })
        })
        .collect::<Result<Vec<_>>>()?;
    if !observations
        .iter()
        .any(|record| record.month.year() == through - 9)
    {
        return Err(invalid("BLS returned less than the requested history."));
    }
    let series = Series {
        provider: "U.S. Bureau of Labor Statistics".into(),
        series_key: id.code().into(),
        unit: id.unit(),
        cadence: Cadence::Monthly,
        source: id.source(through).source_url,
        terms: "https://www.bls.gov/opub/copyright-information.htm".into(),
    };
    Ok((series, observations))
}

fn from_csv(raw: &[u8]) -> Result<Vec<Observation>> {
    let mut reader = csv::ReaderBuilder::new()
        .trim(csv::Trim::All)
        .from_reader(raw);
    if !reader
        .headers()
        .map_err(|_| invalid("The monthly CSV header could not be read."))?
        .iter()
        .eq(["month", "value"])
    {
        return Err(invalid("Use two CSV columns named month and value."));
    }
    reader
        .records()
        .map(|row| {
            let row = row.map_err(|_| invalid("A monthly CSV row could not be read."))?;
            Ok(Observation {
                month: parse_month(&row[0])?,
                value: parse_value(&row[1])?,
            })
        })
        .collect()
}

fn parse_month(value: &str) -> Result<NaiveDate> {
    if value.len() != 7 || value.as_bytes()[4] != b'-' {
        return Err(invalid("Use months written as YYYY-MM."));
    }
    format!("{value}-01")
        .parse()
        .map_err(|_| invalid("Use valid calendar months written as YYYY-MM."))
}

fn parse_value(value: &str) -> Result<Option<f64>> {
    if value.is_empty() {
        return Ok(None);
    }
    value
        .parse()
        .map(Some)
        .map_err(|_| invalid("Use a number or leave a missing value blank."))
}

impl Input {
    fn normalize(&mut self) -> Result<()> {
        validate_text("Series name", &self.series.series_key)?;
        validate_text("Data source", &self.series.source)?;
        validate_text("Provider", &self.series.provider)?;
        validate_text("Terms", &self.series.terms)?;
        if self.schema_version != 1
            || self.series.cadence != Cadence::Monthly
            || !valid_sha256(&self.source_sha256)
            || self.observations.is_empty()
            || self.observations.len() > MAX_MONTHS
        {
            return Err(invalid(
                "Use a named monthly series with at most 1,200 observations.",
            ));
        }
        self.observations.sort_unstable_by_key(|row| row.month);
        let collected_month = self
            .collected_at
            .date_naive()
            .with_day(1)
            .expect("month start");
        if self
            .observations
            .windows(2)
            .any(|pair| pair[0].month == pair[1].month)
            || self.observations.iter().any(|row| {
                row.month.day() != 1
                    || row.month >= collected_month
                    || row
                        .value
                        .is_some_and(|value| !value.is_finite() || value.abs() > 1e90)
            })
        {
            return Err(invalid(
                "Use one finite value or missing marker per completed month.",
            ));
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Case {
    month: NaiveDate,
    observed: f64,
    previous_value_fit: f64,
    last_value: f64,
    year_earlier: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Errors {
    previous_value_fit: f64,
    last_value: f64,
    year_earlier: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Report {
    schema_version: u32,
    recipe: String,
    input_sha256: String,
    input: Input,
    train_from: NaiveDate,
    train_through: NaiveDate,
    training_pairs: usize,
    holdout_months: u32,
    holdout_through: NaiveDate,
    fit: PreviousValueFit,
    checked: Vec<Case>,
    excluded_months: Vec<NaiveDate>,
    mean_absolute_errors: Errors,
}

impl Report {
    pub fn train(mut input: Input, holdout_months: u32) -> Result<Self> {
        input.normalize()?;
        if !matches!(holdout_months, 12 | 24 | 36) {
            return Err(invalid("Choose 12, 24, or 36 later months to check."));
        }
        let holdout_through = input.observations.last().expect("checked history").month;
        let train_through = before(holdout_through, holdout_months)?;
        let train_from = before(train_through, HISTORY_MONTHS as u32 - 1)?;
        if input.observations[0].month > train_from {
            return Err(invalid(
                "Collect 60 months for training in addition to the later months you want to check.",
            ));
        }
        let values = input
            .observations
            .iter()
            .filter_map(|row| row.value.map(|value| (row.month, value)))
            .collect::<BTreeMap<_, _>>();
        let mut pairs = Vec::new();
        let training = months_after(train_from, HISTORY_MONTHS as u32 - 1)?;
        for month in training {
            if let Some((&previous, &today)) =
                values.get(&before(month, 1)?).zip(values.get(&month))
            {
                pairs.push((previous, today));
            }
        }
        if pairs.len() < MIN_PAIRS {
            return Err(invalid(
                "The training window needs at least 48 adjacent pairs with values.",
            ));
        }
        let fit = PreviousValueFit::fit(pairs.iter().copied());
        let mut checked = Vec::new();
        let mut excluded_months = Vec::new();
        for month in months_after(train_through, holdout_months)? {
            match (
                values.get(&month),
                values.get(&before(month, 1)?),
                values.get(&before(month, 12)?),
            ) {
                (Some(&observed), Some(&last_value), Some(&year_earlier)) => {
                    let prediction = fit.predict(last_value);
                    if !prediction.is_finite() || prediction.abs() > 1e140 {
                        return Err(invalid("The fitted model exceeded its numeric range."));
                    }
                    checked.push(Case {
                        month,
                        observed,
                        previous_value_fit: prediction,
                        last_value,
                        year_earlier,
                    });
                }
                _ => excluded_months.push(month),
            }
        }
        if checked.len() < (holdout_months as usize * 4).div_ceil(5) {
            return Err(invalid(
                "At least 80% of the later months need an observation and both reference values.",
            ));
        }
        let average_error = |prediction: fn(&Case) -> f64| {
            checked
                .iter()
                .map(|case| (prediction(case) - case.observed).abs())
                .sum::<f64>()
                / checked.len() as f64
        };
        let mean_absolute_errors = Errors {
            previous_value_fit: average_error(|case| case.previous_value_fit),
            last_value: average_error(|case| case.last_value),
            year_earlier: average_error(|case| case.year_earlier),
        };
        Ok(Self {
            schema_version: 1,
            recipe: RECIPE.into(),
            input_sha256: digest(&(RECIPE, &input, holdout_months))?,
            input,
            train_from,
            train_through,
            training_pairs: pairs.len(),
            holdout_months,
            holdout_through,
            fit,
            checked,
            excluded_months,
            mean_absolute_errors,
        })
    }

    pub fn replay(&self) -> Result<Self> {
        let repeated = Self::train(self.input.clone(), self.holdout_months)?;
        if &repeated != self {
            return Err(invalid(
                "The fitted model or check results differ from the saved inputs.",
            ));
        }
        Ok(repeated)
    }
}

fn before(month: NaiveDate, count: u32) -> Result<NaiveDate> {
    month
        .checked_sub_months(Months::new(count))
        .ok_or_else(|| invalid("A month is outside the supported calendar."))
}

fn months_after(month: NaiveDate, count: u32) -> Result<Vec<NaiveDate>> {
    (1..=count)
        .map(|step| {
            month
                .checked_add_months(Months::new(step))
                .ok_or_else(|| invalid("A month is outside the supported calendar."))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn history() -> Input {
        let mut csv = String::from("month,value\n");
        let first: NaiveDate = "2018-01-01".parse().unwrap();
        for step in 0..96 {
            use std::fmt::Write;
            let month = first.checked_add_months(Months::new(step)).unwrap();
            writeln!(csv, "{},{}", month.format("%Y-%m"), 90 + step).unwrap();
        }
        collect(
            Collection::Csv {
                name: "Training test".into(),
                unit: Unit::Index,
                source: "Test fixture".into(),
            },
            csv.as_bytes(),
            "2026-02-01T00:00:00Z".parse().unwrap(),
        )
        .unwrap()
    }

    #[test]
    fn later_values_change_the_errors_without_changing_the_fit() {
        let source = history();
        let first = Report::train(source.clone(), 24).unwrap();
        let mut changed = source;
        for row in changed.observations.iter_mut().skip(72) {
            row.value = row.value.map(|value| value + 100.0);
        }
        let second = Report::train(changed, 24).unwrap();
        assert_eq!(first.fit, second.fit);
        assert_eq!(first.training_pairs, 59);
        assert_eq!(first.train_through.to_string(), "2023-12-01");
        assert_eq!(first.checked.len(), 24);
        assert_eq!(first.mean_absolute_errors.previous_value_fit, 0.0);
        assert_eq!(first.mean_absolute_errors.last_value, 1.0);
        assert_eq!(first.mean_absolute_errors.year_earlier, 12.0);
        assert_ne!(first.mean_absolute_errors, second.mean_absolute_errors);
        assert_eq!(first.replay().unwrap(), first);
        let mut modified = second;
        modified.fit.slope += 0.1;
        assert!(modified.replay().is_err());
    }

    #[test]
    fn training_omits_gaps_and_compares_the_same_later_months() {
        let mut source = history();
        source.observations[45].value = None;
        let absent = source.observations.remove(75).month;
        let adjacent = absent.checked_add_months(Months::new(1)).unwrap();
        let year_after = absent.checked_add_months(Months::new(12)).unwrap();
        let report = Report::train(source, 24).unwrap();
        assert_eq!(report.training_pairs, 57);
        assert_eq!(report.excluded_months, [absent, adjacent, year_after]);
        assert_eq!(report.checked.len(), 21);
    }
}
