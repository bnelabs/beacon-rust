pub mod pcpi;
pub mod training;

use std::collections::BTreeMap;

use chrono::{DateTime, Datelike, Months, NaiveDate, Utc};
use rand::{RngExt, SeedableRng, rngs::ChaCha8Rng};
use serde::{Deserialize, Serialize};

use crate::model::{Cadence, Series, validate_text};
use crate::{DataKind, Result, digest, invalid, valid_sha256};

pub const METHOD: &str = "monthly-vintage-comparison-v1";
const METHODS: [&str; 4] = [
    "last_value",
    "year_earlier",
    "previous_value_fit",
    "median_change",
];
const HISTORY_MONTHS: usize = 60;
const RANGE_COVERAGE: f64 = 0.9;
const MIN_CHECKS: usize = 12;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Input {
    pub schema_version: u32,
    pub series: Series,
    pub data_kind: DataKind,
    pub source_sha256: String,
    pub collected_at: DateTime<Utc>,
    pub calibration_from: NaiveDate,
    pub calibration_through: NaiveDate,
    pub evaluation_from: NaiveDate,
    pub evaluation_through: NaiveDate,
    pub vintages: Vec<Vintage>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Vintage {
    pub month: NaiveDate,
    pub observations: Vec<Observation>,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Observation {
    pub month: NaiveDate,
    pub value: Option<f64>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Report {
    pub schema_version: u32,
    pub method: String,
    pub input_sha256: String,
    pub input: Input,
    pub history_months: usize,
    pub range_target_coverage: f64,
    pub calibration_cases: Vec<Case>,
    pub evaluation_cases: Vec<Case>,
    pub exclusions: Vec<Exclusion>,
    pub metrics: Vec<Metrics>,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Case {
    pub origin_month: NaiveDate,
    pub observed_archive_month: NaiveDate,
    pub observed: f64,
    pub predictions: [f64; METHODS.len()],
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Exclusion {
    pub origin_month: NaiveDate,
    pub reason: ExclusionReason,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExclusionReason {
    MissingArchive,
    MissingAdjacentObservations,
    MissingFollowingArchive,
    MissingObservedValue,
    NumericRange,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Metrics {
    pub method: String,
    pub mean_absolute_error: f64,
    pub range_coverage: f64,
    pub mean_range_width: f64,
    pub difference_vs_last_value: Option<PairedError>,
    pub difference_vs_previous_value: Option<PairedError>,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PairedError {
    pub mean_difference: f64,
    pub lower_95: f64,
    pub upper_95: f64,
}

impl Report {
    pub fn new(mut input: Input) -> Result<Self> {
        input.normalize()?;
        let vintages = input
            .vintages
            .iter()
            .map(|vintage| (vintage.month, vintage))
            .collect::<BTreeMap<_, _>>();
        let mut exclusions = Vec::new();
        let calibration = collect_cases(
            input.calibration_from,
            input.calibration_through,
            &vintages,
            &mut exclusions,
        )?;
        let evaluation = collect_cases(
            input.evaluation_from,
            input.evaluation_through,
            &vintages,
            &mut exclusions,
        )?;
        if calibration.len() < MIN_CHECKS || evaluation.len() < MIN_CHECKS {
            return Err(invalid(
                "Provide at least twelve comparable months for setting ranges and twelve for evaluating them.",
            ));
        }
        let metrics = METHODS
            .iter()
            .enumerate()
            .map(|(index, name)| measure(name, index, &calibration, &evaluation))
            .collect();
        let input_sha256 = digest(&(METHOD, &input))?;
        Ok(Self {
            schema_version: 1,
            method: METHOD.to_owned(),
            input_sha256,
            input,
            history_months: HISTORY_MONTHS,
            range_target_coverage: RANGE_COVERAGE,
            calibration_cases: calibration,
            evaluation_cases: evaluation,
            exclusions,
            metrics,
        })
    }

    pub fn replay(&self) -> Result<Self> {
        let verified = Self::new(self.input.clone())?;
        if &verified != self {
            return Err(invalid(
                "The forecast result differs from the saved comparison.",
            ));
        }
        Ok(verified)
    }
}

impl Input {
    fn normalize(&mut self) -> Result<()> {
        for (label, value) in [
            ("Provider", self.series.provider.as_str()),
            ("Series key", self.series.series_key.as_str()),
            ("Data source", self.series.source.as_str()),
            ("Source terms", self.series.terms.as_str()),
        ] {
            validate_text(label, value)?;
        }
        if self.schema_version != 1
            || self.series.cadence != Cadence::Monthly
            || !valid_sha256(&self.source_sha256)
        {
            return Err(invalid(
                "Provide monthly data with schema 1 and the SHA-256 of the source file.",
            ));
        }
        let cutoffs = [
            self.calibration_from,
            self.calibration_through,
            self.evaluation_from,
            self.evaluation_through,
        ];
        if cutoffs.iter().any(|day| day.day() != 1)
            || !(cutoffs[0] <= cutoffs[1] && cutoffs[1] < cutoffs[2] && cutoffs[2] <= cutoffs[3])
            || cutoffs[0]
                .checked_add_months(Months::new(600))
                .is_none_or(|limit| cutoffs[3] >= limit)
            || self.vintages.len() > 601
        {
            return Err(invalid(
                "Choose ordered, nonoverlapping months within a 50-year comparison.",
            ));
        }
        self.vintages.sort_unstable_by_key(|vintage| vintage.month);
        if self
            .vintages
            .windows(2)
            .any(|pair| pair[0].month == pair[1].month)
        {
            return Err(invalid("Each monthly archive must have a distinct date."));
        }
        for vintage in &mut self.vintages {
            if vintage.month.day() != 1
                || vintage.month > self.collected_at.date_naive()
                || vintage.observations.len() > 1_200
            {
                return Err(invalid(
                    "Use monthly archive dates through the collection date and at most 1,200 values per archive.",
                ));
            }
            vintage
                .observations
                .sort_unstable_by_key(|value| value.month);
            if vintage
                .observations
                .windows(2)
                .any(|pair| pair[0].month == pair[1].month)
                || vintage.observations.iter().any(|record| {
                    record.month.day() != 1
                        || record.month >= vintage.month
                        || record
                            .value
                            .is_some_and(|value| !value.is_finite() || value.abs() > 1e90)
                })
            {
                return Err(invalid(
                    "Each archive needs distinct earlier observation months and finite values or a missing marker.",
                ));
            }
        }
        Ok(())
    }
}

fn collect_cases(
    from: NaiveDate,
    through: NaiveDate,
    vintages: &BTreeMap<NaiveDate, &Vintage>,
    exclusions: &mut Vec<Exclusion>,
) -> Result<Vec<Case>> {
    let mut cases = Vec::new();
    let mut origin = from;
    loop {
        let following = origin
            .checked_add_months(Months::new(1))
            .ok_or_else(|| invalid("The following month is outside the supported calendar."))?;
        match score_month(origin, following, vintages) {
            Ok(case) => cases.push(case),
            Err(reason) => exclusions.push(Exclusion {
                origin_month: origin,
                reason,
            }),
        }
        if origin == through {
            return Ok(cases);
        }
        origin = following;
    }
}

fn score_month(
    origin: NaiveDate,
    following: NaiveDate,
    vintages: &BTreeMap<NaiveDate, &Vintage>,
) -> std::result::Result<Case, ExclusionReason> {
    let vintage = vintages
        .get(&origin)
        .ok_or(ExclusionReason::MissingArchive)?;
    let first = origin
        .checked_sub_months(Months::new(HISTORY_MONTHS as u32))
        .ok_or(ExclusionReason::MissingAdjacentObservations)?;
    let observations = &vintage.observations;
    let start = observations.partition_point(|record| record.month < first);
    let history = &observations[start..];
    if history.len() != HISTORY_MONTHS {
        return Err(ExclusionReason::MissingAdjacentObservations);
    }
    let series = history
        .iter()
        .map(|record| record.value)
        .collect::<Option<Vec<_>>>()
        .ok_or(ExclusionReason::MissingAdjacentObservations)?;
    let later = vintages
        .get(&following)
        .ok_or(ExclusionReason::MissingFollowingArchive)?;
    let observed = later
        .observations
        .binary_search_by_key(&origin, |record| record.month)
        .ok()
        .and_then(|index| later.observations[index].value)
        .ok_or(ExclusionReason::MissingObservedValue)?;
    let predictions = predict(&series);
    if predictions
        .iter()
        .any(|value| !value.is_finite() || value.abs() > 1e140)
    {
        return Err(ExclusionReason::NumericRange);
    }
    Ok(Case {
        origin_month: origin,
        observed_archive_month: following,
        observed,
        predictions,
    })
}

fn predict(history: &[f64]) -> [f64; METHODS.len()] {
    let last = history[history.len() - 1];
    let pairs = history.iter().copied().zip(history.iter().copied().skip(1));
    let forecast = PreviousValueFit::fit(pairs).predict(last);
    let mut changes = history
        .windows(2)
        .map(|pair| pair[1] - pair[0])
        .collect::<Vec<_>>();
    changes.sort_unstable_by(f64::total_cmp);
    [
        last,
        history[history.len() - 12],
        forecast,
        last + changes[changes.len() / 2],
    ]
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct PreviousValueFit {
    previous_mean: f64,
    next_mean: f64,
    slope: f64,
}

impl PreviousValueFit {
    fn fit(pairs: impl Iterator<Item = (f64, f64)> + Clone) -> Self {
        let count = pairs.clone().count() as f64;
        let previous_mean = pairs.clone().map(|(previous, _)| previous).sum::<f64>() / count;
        let next_mean = pairs.clone().map(|(_, next)| next).sum::<f64>() / count;
        let (covariance, spread) = pairs.fold((0., 0.), |(cross, spread), (previous, next)| {
            let centered = previous - previous_mean;
            (
                cross + centered * (next - next_mean),
                spread + centered.powi(2),
            )
        });
        Self {
            previous_mean,
            next_mean,
            slope: if spread > 0.0 {
                covariance / spread
            } else {
                0.0
            },
        }
    }

    fn predict(self, previous: f64) -> f64 {
        self.next_mean + self.slope * (previous - self.previous_mean)
    }
}

fn absolute_error(case: &Case, index: usize) -> f64 {
    (case.predictions[index] - case.observed).abs()
}

fn measure(name: &str, index: usize, calibration: &[Case], evaluation: &[Case]) -> Metrics {
    let mut errors = calibration
        .iter()
        .map(|case| absolute_error(case, index))
        .collect::<Vec<_>>();
    errors.sort_unstable_by(f64::total_cmp);
    let rank = (((errors.len() + 1) * 9).div_ceil(10)).min(errors.len());
    let half_width = errors[rank - 1];
    let count = evaluation.len() as f64;
    Metrics {
        method: name.to_owned(),
        mean_absolute_error: evaluation
            .iter()
            .map(|case| absolute_error(case, index))
            .sum::<f64>()
            / count,
        range_coverage: evaluation
            .iter()
            .filter(|case| absolute_error(case, index) <= half_width)
            .count() as f64
            / count,
        mean_range_width: 2. * half_width,
        difference_vs_last_value: (index != 0).then(|| paired_error(evaluation, index, 0)),
        difference_vs_previous_value: (index != 2).then(|| paired_error(evaluation, index, 2)),
    }
}

fn paired_error(cases: &[Case], index: usize, reference: usize) -> PairedError {
    let mut quarters: BTreeMap<(i32, u32), (f64, usize)> = BTreeMap::new();
    for case in cases {
        let quarter = (case.origin_month.year(), case.origin_month.month0() / 3);
        let totals = quarters.entry(quarter).or_default();
        totals.0 += absolute_error(case, index) - absolute_error(case, reference);
        totals.1 += 1;
    }
    let mut rng = ChaCha8Rng::seed_from_u64(1729);
    let blocks = quarters.values().copied().collect::<Vec<_>>();
    let mut draws = (0..2_000)
        .map(|_| {
            let (sum, count) = blocks.iter().fold((0., 0), |(sum, count), _| {
                let (value, months) = blocks[rng.random_range(0..blocks.len())];
                (sum + value, count + months)
            });
            sum / count as f64
        })
        .collect::<Vec<_>>();
    draws.sort_unstable_by(f64::total_cmp);
    PairedError {
        mean_difference: blocks.iter().map(|(value, _)| value).sum::<f64>() / cases.len() as f64,
        lower_95: draws[50],
        upper_95: draws[1949],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Unit;

    fn input() -> Input {
        let start = NaiveDate::from_ymd_opt(2019, 1, 1).unwrap();
        let vintages = (0..25)
            .map(|offset| {
                let month = start.checked_add_months(Months::new(offset)).unwrap();
                let observations = (1..=60)
                    .rev()
                    .map(|lag| Observation {
                        month: month.checked_sub_months(Months::new(lag)).unwrap(),
                        value: Some(400. + f64::from(offset) - f64::from(lag)),
                    })
                    .collect();
                Vintage {
                    month,
                    observations,
                }
            })
            .collect();
        Input {
            schema_version: 1,
            series: Series {
                provider: "Test series".into(),
                series_key: "LINEAR.MONTHLY".into(),
                unit: Unit::Index,
                cadence: Cadence::Monthly,
                source: "Controlled data".into(),
                terms: "Fictional test".into(),
            },
            data_kind: DataKind::Synthetic,
            source_sha256: "a".repeat(64),
            collected_at: start
                .checked_add_months(Months::new(25))
                .unwrap()
                .and_hms_opt(0, 0, 0)
                .unwrap()
                .and_utc(),
            calibration_from: start,
            calibration_through: start.checked_add_months(Months::new(11)).unwrap(),
            evaluation_from: start.checked_add_months(Months::new(12)).unwrap(),
            evaluation_through: start.checked_add_months(Months::new(23)).unwrap(),
            vintages,
        }
    }

    #[test]
    fn uses_each_months_archive_and_scores_all_methods_on_the_same_values() {
        let original = input();
        let report = Report::new(original.clone()).unwrap();
        assert_eq!(report.calibration_cases.len(), 12);
        assert_eq!(report.evaluation_cases.len(), 12);
        assert!(report.exclusions.is_empty());
        let metrics = &report.metrics;
        assert!((metrics[0].mean_absolute_error - 1.).abs() < 1e-12);
        assert!((metrics[1].mean_absolute_error - 12.).abs() < 1e-12);
        assert!(metrics[2].mean_absolute_error.abs() < 1e-12);
        assert!(metrics[3].mean_absolute_error.abs() < 1e-12);
        assert_eq!(report.replay().unwrap(), report);

        let mut changed = original;
        let following_month = &mut changed.vintages[13];
        let prior_index = following_month.observations.len() - 2;
        *following_month.observations[prior_index]
            .value
            .as_mut()
            .unwrap() += 50.;
        let changed = Report::new(changed).unwrap();
        assert_eq!(changed.evaluation_cases[0], report.evaluation_cases[0]);
        assert_ne!(
            changed.evaluation_cases[1].predictions,
            report.evaluation_cases[1].predictions
        );
    }

    #[test]
    fn refuses_a_report_with_too_few_matched_months_or_a_future_observation() {
        let mut missing = input();
        missing.vintages[5].observations[12].value = None;
        assert!(
            Report::new(missing)
                .unwrap_err()
                .to_string()
                .contains("at least twelve")
        );
        let mut future = input();
        future.vintages[5].observations[0].month = future.vintages[5].month;
        assert!(
            Report::new(future)
                .unwrap_err()
                .to_string()
                .contains("distinct earlier observation months")
        );
    }
}
