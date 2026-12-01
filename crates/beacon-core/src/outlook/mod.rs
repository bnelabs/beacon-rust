//! Fixed chronological research study using the releases that were available at each cutoff.
mod archive;
pub mod bank_balance;
pub mod discount_window;
pub mod monthly;
mod trees;

use std::collections::BTreeMap;

use chrono::{Datelike, Months, NaiveDate};
use serde::{Deserialize, Serialize};

use crate::{Result, digest, invalid};
pub use archive::{Archive, Indicator, MAX_WORKBOOK_BYTES, Vintage};

pub const RECIPE: &str = "multi-indicator-vintage-study-1";
pub const HISTORY_FROM: NaiveDate = day(2004, 1);
pub const HISTORY_THROUGH: NaiveDate = day(2026, 10);
pub const CALIBRATION_FROM: NaiveDate = day(2014, 1);
pub const CALIBRATION_THROUGH: NaiveDate = day(2018, 9);
pub const EVALUATION_FROM: NaiveDate = day(2019, 1);
pub const EVALUATION_THROUGH: NaiveDate = day(2026, 7);

pub const METHODS: [&str; 5] = [
    "Last level",
    "Same months last year",
    "Previous change",
    "Typical recent change",
    "Similar earlier conditions",
];
const INDICATORS: [Indicator; 3] = [
    Indicator::Production,
    Indicator::Housing,
    Indicator::Payrolls,
];
const CANDIDATE: usize = METHODS.len() - 1;
const LAGS: usize = 13;
const FEATURES: usize = 6;
const HORIZONS: [u32; 2] = [1, 3];
const WINDOW: u32 = 120;
const MIN_TRAINING: usize = 60;
const NEIGHBORS: usize = 12;
const MIN_CALIBRATION: usize = 24;
const MIN_EVALUATION: usize = 48;

const fn day(year: i32, month: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(year, month, 1).expect("known month")
}
fn later(date: NaiveDate, months: u32) -> NaiveDate {
    date.checked_add_months(Months::new(months))
        .expect("inside study calendar")
}
fn earlier(date: NaiveDate, months: u32) -> NaiveDate {
    date.checked_sub_months(Months::new(months))
        .expect("inside study calendar")
}
fn months(from: NaiveDate, through: NaiveDate) -> impl Iterator<Item = NaiveDate> {
    std::iter::successors(Some(from), |month| Some(later(*month, 1)))
        .take_while(move |month| *month <= through)
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Input {
    pub schema_version: u32,
    pub archives: Vec<Archive>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Report {
    pub recipe: String,
    pub input_sha256: String,
    pub input: Input,
    pub sections: Vec<Section>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Section {
    pub indicator: Indicator,
    pub horizon: u32,
    pub calibration: Vec<Case>,
    pub evaluation: Vec<Case>,
    pub exclusions: Vec<Exclusion>,
    pub metrics: Vec<Metric>,
    pub comparisons: Vec<Comparison>,
    pub strongest_calibration: Option<usize>,
    pub retrospective_pass: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Case {
    pub origin: NaiveDate,
    pub outcome_archive: NaiveDate,
    pub observed: f64,
    pub predictions: [f64; METHODS.len()],
    pub features: [f64; FEATURES],
    pub fitting_cases: usize,
    pub latest_training_release: NaiveDate,
    pub matched_origins: [NaiveDate; NEIGHBORS],
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Exclusion {
    pub origin: NaiveDate,
    pub reason: ExclusionReason,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExclusionReason {
    MissingFeatures,
    MissingOutcome,
    MissingSeason,
    InsufficientTraining,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Metric {
    pub method: usize,
    pub calibration_mae: f64,
    pub mean_absolute_error: f64,
    pub range_half_width: f64,
    pub covered: usize,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Comparison {
    pub reference: usize,
    pub mean_difference: f64,
    pub lower_95: f64,
    pub upper_95: f64,
}

impl Report {
    pub fn fit(mut input: Input) -> Result<Self> {
        input
            .archives
            .sort_unstable_by_key(|archive| archive.indicator);
        if input.schema_version != 1
            || !input
                .archives
                .iter()
                .map(|archive| archive.indicator)
                .eq(INDICATORS)
        {
            return Err(invalid(
                "Provide exactly one archive for each of the three named indicators.",
            ));
        }
        for archive in &input.archives {
            archive.verify()?;
        }
        let panel = Panel::new(&input.archives);
        let sections = INDICATORS
            .into_iter()
            .enumerate()
            .flat_map(|(series, indicator)| {
                let panel = &panel;
                HORIZONS
                    .into_iter()
                    .map(move |horizon| section(panel, series, indicator, horizon))
            })
            .collect();
        Ok(Self {
            recipe: RECIPE.into(),
            input_sha256: digest(&(RECIPE, &input))?,
            input,
            sections,
        })
    }

    pub fn replay(&self) -> Result<Self> {
        let verified = Self::fit(self.input.clone())?;
        if &verified != self {
            return Err(invalid("The saved forecast study did not reproduce."));
        }
        Ok(verified)
    }

    pub fn summary(&self) -> serde_json::Value {
        serde_json::json!({
            "recipe": self.recipe,
            "input_sha256": self.input_sha256,
            "units": "log percent",
            "methods": METHODS,
            "calibration": [CALIBRATION_FROM, CALIBRATION_THROUGH],
            "evaluation": [EVALUATION_FROM, EVALUATION_THROUGH],
            "sources": self.input.archives.iter().map(|archive| serde_json::json!({
                "indicator": archive.indicator,
                "publisher_url": archive.indicator.source(),
                "acquired_at": archive.acquired_at,
                "workbook_sha256": archive.workbook_sha256,
                "archive_months": archive.vintages.len(),
            })).collect::<Vec<_>>(),
            "checks": self.sections.iter().map(|section| serde_json::json!({
                "indicator": section.indicator,
                "horizon_months": section.horizon,
                "later_dates": section.evaluation.len(),
                "calibration_dates": section.calibration.len(),
                "excluded_dates": section.exclusions.len(),
                "strongest_calibration": section.strongest_calibration,
                "metrics": section.metrics,
                "comparisons": section.comparisons,
                "retrospective_pass": section.retrospective_pass,
            })).collect::<Vec<_>>(),
        })
    }
}

struct Panel<'a> {
    releases: [BTreeMap<NaiveDate, &'a Vintage>; INDICATORS.len()],
    features: BTreeMap<NaiveDate, [f64; FEATURES]>,
}

impl<'a> Panel<'a> {
    fn new(archives: &'a [Archive]) -> Self {
        let mut panel = Self {
            releases: std::array::from_fn(|i| {
                archives[i].vintages.iter().map(|v| (v.month, v)).collect()
            }),
            features: BTreeMap::new(),
        };
        for origin in months(HISTORY_FROM, HISTORY_THROUGH) {
            let mut row = [0.0; FEATURES];
            let available = (0..INDICATORS.len()).all(|i| {
                let Some(one) = panel.growth(i, origin, 1, 2) else {
                    return false;
                };
                let Some(three) = panel.growth(i, origin, 1, 4) else {
                    return false;
                };
                row[i * 2] = one;
                row[i * 2 + 1] = three;
                true
            });
            if available {
                panel.features.insert(origin, row);
            }
        }
        panel
    }

    fn growth(
        &self,
        series: usize,
        archive: NaiveDate,
        end_lag: usize,
        start_lag: usize,
    ) -> Option<f64> {
        let vintage = self.releases[series].get(&archive)?;
        let end = vintage.levels[end_lag - 1]?;
        let start = vintage.levels[start_lag - 1]?;
        Some(rounded(100.0 * (end / start).ln()))
    }

    fn outcome(&self, series: usize, origin: NaiveDate, horizon: u32) -> Option<f64> {
        self.growth(series, later(origin, horizon), 1, horizon as usize + 1)
    }

    fn case(
        &self,
        series: usize,
        origin: NaiveDate,
        horizon: u32,
    ) -> std::result::Result<Case, ExclusionReason> {
        use ExclusionReason::*;
        let &features = self.features.get(&origin).ok_or(MissingFeatures)?;
        let observed = self
            .outcome(series, origin, horizon)
            .ok_or(MissingOutcome)?;
        let seasonal = self
            .growth(series, origin, LAGS - horizon as usize, LAGS)
            .ok_or(MissingSeason)?;

        let first = earlier(origin, WINDOW);
        let training: Vec<_> = self
            .features
            .range(first..=earlier(origin, horizon))
            .filter_map(|(&month, features)| {
                Some((month, features, self.outcome(series, month, horizon)?))
            })
            .collect();
        if training.len() < MIN_TRAINING {
            return Err(InsufficientTraining);
        }
        let changes: Vec<_> = months(first, earlier(origin, 1))
            .filter_map(|month| Some((month, self.outcome(series, month, 1)?)))
            .collect();
        let current = features[series * 2];
        let previous = previous_change(&changes, current, horizon).ok_or(InsufficientTraining)?;
        let typical =
            median(changes.iter().map(|(_, value)| *value).collect()) * f64::from(horizon);

        let scales: [f64; FEATURES] = std::array::from_fn(|i| {
            let center = median(training.iter().map(|(_, values, _)| values[i]).collect());
            median(
                training
                    .iter()
                    .map(|(_, values, _)| (values[i] - center).abs())
                    .collect(),
            )
            .max(0.05)
        });
        let mut matches: Vec<_> = training
            .iter()
            .map(|(month, example, outcome)| {
                let distance: f64 = (0..FEATURES)
                    .map(|i| (features[i] - example[i]).abs() / scales[i])
                    .sum();
                (distance, *month, *outcome)
            })
            .collect();
        matches
            .sort_unstable_by(|left, right| left.0.total_cmp(&right.0).then(left.1.cmp(&right.1)));
        let predicted = median(matches[..NEIGHBORS].iter().map(|row| row.2).collect());
        Ok(Case {
            origin,
            outcome_archive: later(origin, horizon),
            observed,
            predictions: [
                0.0,
                seasonal,
                rounded(previous),
                rounded(typical),
                rounded(predicted),
            ],
            features,
            fitting_cases: training.len(),
            latest_training_release: later(training.last().expect("enough examples").0, horizon)
                .max(later(changes.last().expect("enough previous cases").0, 1)),
            matched_origins: std::array::from_fn(|i| matches[i].1),
        })
    }
}

fn previous_change(changes: &[(NaiveDate, f64)], current: f64, horizon: u32) -> Option<f64> {
    let pairs: Vec<_> = changes
        .windows(2)
        .filter(|pair| later(pair[0].0, 1) == pair[1].0)
        .map(|pair| (pair[0].1, pair[1].1))
        .collect();
    if pairs.len() < MIN_TRAINING {
        return None;
    }
    let count = pairs.len() as f64;
    let x = pairs.iter().map(|pair| pair.0).sum::<f64>() / count;
    let y = pairs.iter().map(|pair| pair.1).sum::<f64>() / count;
    let variance = pairs.iter().map(|pair| (pair.0 - x).powi(2)).sum::<f64>();
    let slope = if variance <= 1.0e-16 {
        0.0
    } else {
        (pairs
            .iter()
            .map(|pair| (pair.0 - x) * (pair.1 - y))
            .sum::<f64>()
            / variance)
            .clamp(-0.98, 0.98)
    };
    let intercept = y - slope * x;
    let mut last = current;
    let mut cumulative = 0.0;
    for _ in 0..horizon {
        last = intercept + slope * last;
        cumulative += last;
    }
    Some(cumulative)
}

fn section(panel: &Panel<'_>, series: usize, indicator: Indicator, horizon: u32) -> Section {
    let mut exclusions = Vec::new();
    let mut collect = |from, through| {
        months(from, through)
            .filter_map(|origin| match panel.case(series, origin, horizon) {
                Ok(case) => Some(case),
                Err(reason) => {
                    exclusions.push(Exclusion { origin, reason });
                    None
                }
            })
            .collect::<Vec<_>>()
    };
    let calibration = collect(CALIBRATION_FROM, CALIBRATION_THROUGH);
    let evaluation = collect(EVALUATION_FROM, EVALUATION_THROUGH);
    let ready = calibration.len() >= MIN_CALIBRATION && evaluation.len() >= MIN_EVALUATION;
    let metrics: Vec<_> = if ready {
        (0..METHODS.len())
            .map(|method| measure(method, &calibration, &evaluation))
            .collect()
    } else {
        Vec::new()
    };
    let strongest_calibration = metrics
        .iter()
        .take(CANDIDATE)
        .min_by(|left, right| left.calibration_mae.total_cmp(&right.calibration_mae))
        .map(|metric| metric.method);
    let comparisons: Vec<_> = strongest_calibration
        .into_iter()
        .flat_map(|strongest| {
            let mut references = vec![0, 2];
            if !references.contains(&strongest) {
                references.push(strongest);
            }
            references
                .into_iter()
                .map(|reference| compare(reference, &evaluation))
        })
        .collect();
    let retrospective_pass = ready
        && comparisons
            .iter()
            .all(|comparison| comparison.upper_95 < 0.0)
        && metrics[CANDIDATE].covered * 100 >= evaluation.len() * 85;
    Section {
        indicator,
        horizon,
        calibration,
        evaluation,
        exclusions,
        metrics,
        comparisons,
        strongest_calibration,
        retrospective_pass,
    }
}

fn measure(method: usize, calibration: &[Case], evaluation: &[Case]) -> Metric {
    let mut errors: Vec<_> = calibration.iter().map(|case| error(case, method)).collect();
    let calibration_mae = rounded(mean(&errors));
    errors.sort_unstable_by(f64::total_cmp);
    let k = ((errors.len() + 1) * 9).div_ceil(10).min(errors.len());
    let range_half_width = errors[k - 1];
    Metric {
        method,
        calibration_mae,
        mean_absolute_error: rounded(
            evaluation
                .iter()
                .map(|case| error(case, method))
                .sum::<f64>()
                / evaluation.len() as f64,
        ),
        range_half_width: rounded(range_half_width),
        covered: evaluation
            .iter()
            .filter(|case| error(case, method) <= range_half_width + 1.0e-10)
            .count(),
    }
}

fn compare(reference: usize, evaluation: &[Case]) -> Comparison {
    let differences = evaluation
        .iter()
        .map(|case| (case.origin, error(case, CANDIDATE) - error(case, reference)));
    paired_comparison(reference, differences)
}

fn paired_comparison(
    reference: usize,
    differences: impl Iterator<Item = (NaiveDate, f64)>,
) -> Comparison {
    let mut groups: BTreeMap<(i32, u32), (f64, usize)> = BTreeMap::new();
    let mut total = 0.0;
    let mut dates = 0;
    for (origin, difference) in differences {
        total += difference;
        dates += 1;
        let group = groups
            .entry((origin.year(), origin.month0() / 6))
            .or_default();
        group.0 += difference;
        group.1 += 1;
    }
    let blocks: Vec<_> = groups.into_values().collect();
    let (lower_95, upper_95) = bootstrap_bounds(&blocks);
    Comparison {
        reference,
        mean_difference: rounded(total / f64::from(dates)),
        lower_95: rounded(lower_95),
        upper_95: rounded(upper_95),
    }
}

fn bootstrap_bounds(blocks: &[(f64, usize)]) -> (f64, f64) {
    let mut state = 0xbeac_2026_1201_add5_u64;
    let mut estimates = Vec::with_capacity(1_024);
    for _ in 0..1_024 {
        let mut sum = 0.0;
        let mut count = 0;
        for _ in blocks {
            // A reproducible SplitMix64 draw. All methods use the paired dates.
            state = state.wrapping_add(0x9e37_79b9_7f4a_7c15);
            let mut mixed = state;
            mixed = (mixed ^ (mixed >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
            mixed = (mixed ^ (mixed >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
            let (block, dates) = blocks[((mixed ^ (mixed >> 31)) % blocks.len() as u64) as usize];
            sum += block;
            count += dates;
        }
        estimates.push(sum / count as f64);
    }
    estimates.sort_unstable_by(f64::total_cmp);
    (estimates[25], estimates[998])
}

fn error(case: &Case, method: usize) -> f64 {
    (case.predictions[method] - case.observed).abs()
}
fn mean(values: &[f64]) -> f64 {
    values.iter().sum::<f64>() / values.len() as f64
}
fn median(mut values: Vec<f64>) -> f64 {
    values.sort_unstable_by(f64::total_cmp);
    (values[(values.len() - 1) / 2] + values[values.len() / 2]) / 2.0
}
fn rounded(value: f64) -> f64 {
    if value.abs() < 5.0e-9 {
        0.0
    } else {
        (value * 100_000_000.0).round() / 100_000_000.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{TimeZone, Utc};

    fn demo() -> Input {
        Input {
            schema_version: 1,
            archives: INDICATORS
                .into_iter()
                .enumerate()
                .map(|(i, indicator)| Archive {
                    indicator,
                    acquired_at: Utc.with_ymd_and_hms(2026, 12, 1, 0, 0, 0).unwrap(),
                    workbook_sha256: "a".repeat(64),
                    vintages: months(HISTORY_FROM, HISTORY_THROUGH)
                        .enumerate()
                        .map(|(n, month)| Vintage {
                            month,
                            levels: std::array::from_fn(|lag| {
                                let index = n as f64 - lag as f64;
                                Some(
                                    100.0
                                        + (i + 1) as f64 * index * 0.5
                                        + (index % 7.0).abs() * 0.25,
                                )
                            }),
                        })
                        .collect(),
                })
                .collect(),
        }
    }

    #[test]
    fn later_revisions_change_the_label_without_entering_the_earlier_fit() {
        let mut input = demo();
        let origin = day(2020, 12);
        let outcome = later(origin, 3);
        let first = Panel::new(&input.archives).case(0, origin, 3).unwrap();
        for archive in &mut input.archives {
            archive
                .vintages
                .iter_mut()
                .filter(|vintage| vintage.month > origin)
                .for_each(|vintage| vintage.levels[0] = Some(3000.0));
        }
        let changed = Panel::new(&input.archives).case(0, origin, 3).unwrap();
        assert_eq!(first.predictions, changed.predictions);
        assert_eq!(first.matched_origins, changed.matched_origins);
        assert!(changed.latest_training_release <= origin);
        assert_eq!(changed.outcome_archive, outcome);
        assert_ne!(first.observed, changed.observed);
    }

    #[test]
    fn missing_inputs_and_changed_reports_are_visible() {
        let mut input = demo();
        let absent = day(2022, 1);
        input.archives[1]
            .vintages
            .iter_mut()
            .find(|vintage| vintage.month == absent)
            .unwrap()
            .levels[0] = None;
        let mut report = Report::fit(input).unwrap();
        assert!(report.sections.iter().all(|section| {
            section.exclusions.contains(&Exclusion {
                origin: absent,
                reason: ExclusionReason::MissingFeatures,
            }) && !section.evaluation.iter().any(|case| case.origin == absent)
                && section.metrics.len() == METHODS.len()
        }));
        assert_eq!(report.replay().unwrap(), report);
        report.sections[0].evaluation[0].predictions[0] += 1.0;
        assert!(report.replay().is_err());
    }
}
