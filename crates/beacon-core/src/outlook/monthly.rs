mod trees;

use std::collections::{BTreeMap, BTreeSet};

use chrono::{DateTime, Datelike, NaiveDate, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::{
    Archive, CALIBRATION_FROM, Comparison, EVALUATION_FROM, EVALUATION_THROUGH, HISTORY_FROM,
    INDICATORS, Indicator, MIN_CALIBRATION, MIN_EVALUATION, MIN_TRAINING, Metric, Vintage, WINDOW,
    earlier, later, mean, median, months, paired_comparison, previous_change, rounded,
};
use crate::custom_source::{History, Record};
use crate::{Result, digest, invalid};

pub const RECIPE: &str = "monthly-tree-workbench-1";
pub const METHODS: [&str; 5] = [
    "No change",
    "Same month last year",
    "Previous change",
    "Typical recent change",
    "Boosted trees",
];
const CANDIDATE: usize = METHODS.len() - 1;
const MAX_SERIES: usize = 8;

/// All dates are the first of the month. A cutoff is the last UTC instant of that month.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Plan {
    pub from: NaiveDate,
    pub calibration_from: NaiveDate,
    pub calibration_through: NaiveDate,
    pub evaluation_from: NaiveDate,
    pub through: NaiveDate,
}

impl Plan {
    pub const REFERENCE: Self = Self {
        from: HISTORY_FROM,
        calibration_from: CALIBRATION_FROM,
        calibration_through: super::CALIBRATION_THROUGH,
        evaluation_from: EVALUATION_FROM,
        through: EVALUATION_THROUGH,
    };

    pub fn from_months(values: [&str; 5]) -> Result<Self> {
        let mut dates = Vec::with_capacity(values.len());
        for value in values {
            let month = format!("{}-01", value.trim())
                .parse::<NaiveDate>()
                .map_err(|_| invalid("Enter every month as YYYY-MM."))?;
            dates.push(month);
        }
        let plan = Self {
            from: dates[0],
            calibration_from: dates[1],
            calibration_through: dates[2],
            evaluation_from: dates[3],
            through: dates[4],
        };
        plan.validate()?;
        Ok(plan)
    }

    fn validate(self) -> Result<()> {
        let dates = [
            self.from,
            self.calibration_from,
            self.calibration_through,
            self.evaluation_from,
            self.through,
        ];
        if dates
            .iter()
            .any(|date| date.day() != 1 || !(1901..=2099).contains(&date.year()))
            || self.from >= self.calibration_from
            || self.calibration_from > self.calibration_through
            || self.calibration_through >= self.evaluation_from
            || self.evaluation_from > self.through
            || self.through >= later(self.from, 600)
        {
            return Err(invalid(
                "Use ordered months from 1901 through 2099, with fitting history, separate comparison periods and fewer than 50 years.",
            ));
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Data {
    Publisher { archives: Vec<Archive> },
    Workspace { histories: Vec<History> },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Input {
    pub schema_version: u32,
    pub plan: Plan,
    pub target: String,
    pub data: Data,
}

impl Input {
    pub fn reference(archives: Vec<Archive>) -> Self {
        Self {
            schema_version: 1,
            plan: Plan::REFERENCE,
            target: Indicator::Payrolls.code().into(),
            data: Data::Publisher { archives },
        }
    }

    pub fn workspace(plan: Plan, target: String, histories: Vec<History>) -> Self {
        Self {
            schema_version: 1,
            plan,
            target,
            data: Data::Workspace { histories },
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Report {
    pub recipe: String,
    pub input_sha256: String,
    pub input: Input,
    pub sources: Vec<Coverage>,
    pub forecast_unit: String,
    pub calibration: Vec<Case>,
    pub evaluation: Vec<Case>,
    pub excluded: Vec<Exclusion>,
    pub metrics: Vec<Metric>,
    pub comparisons: Vec<Comparison>,
    pub strongest_calibration: Option<usize>,
    pub retrospective_pass: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Coverage {
    pub id: String,
    pub name: String,
    pub source_unit: String,
    pub complete_months: usize,
    pub examined_months: usize,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Case {
    pub origin: NaiveDate,
    pub outcome_known_by: DateTime<Utc>,
    pub latest_training_label: DateTime<Utc>,
    pub training_cases: usize,
    pub observed: f64,
    pub predictions: [f64; METHODS.len()],
    /// One- and three-month changes in source ID order.
    pub features: Vec<f64>,
    /// Number of learned splits on each corresponding feature for this fit.
    pub splits: Vec<u32>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Exclusion {
    pub origin: NaiveDate,
    pub reason: Reason,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Reason {
    MissingSignals { sources: Vec<String> },
    MissingOutcome,
    MissingSeason,
    InsufficientHistory,
}

impl Report {
    pub fn fit(mut input: Input) -> Result<Self> {
        input.plan.validate()?;
        if input.schema_version != 1 {
            return Err(invalid("Unknown monthly forecast inputs version."));
        }
        let log_percent = matches!(input.data, Data::Publisher { .. });
        let mut columns = match &mut input.data {
            Data::Publisher { archives } => {
                archives.sort_unstable_by_key(|archive| archive.indicator);
                if !archives
                    .iter()
                    .map(|archive| archive.indicator)
                    .eq(INDICATORS)
                {
                    return Err(invalid(
                        "Choose one official workbook for each of the three series.",
                    ));
                }
                let mut columns = Vec::with_capacity(archives.len());
                for archive in archives {
                    archive.verify()?;
                    columns.push(Column::published(archive));
                }
                columns
            }
            Data::Workspace { histories } => {
                histories.sort_unstable_by(|a, b| a.source().id.cmp(&b.source().id));
                if !(2..=MAX_SERIES).contains(&histories.len())
                    || histories
                        .iter()
                        .map(|entry| entry.records().len())
                        .sum::<usize>()
                        > 50_000
                {
                    return Err(invalid(
                        "Select two to eight saved sources with up to 50,000 observations and revisions in total.",
                    ));
                }
                let mut series = BTreeSet::new();
                let mut columns = Vec::with_capacity(histories.len());
                for history in histories {
                    history.validate_stored()?;
                    let source = history.source();
                    if !series.insert((&source.provider, &source.series_key)) {
                        return Err(invalid(
                            "Choose independent series. A provider and series key may only appear once.",
                        ));
                    }
                    columns.push(Column::saved(history));
                }
                columns
            }
        };
        columns.sort_unstable_by(|a, b| a.coverage.id.cmp(&b.coverage.id));
        if columns
            .windows(2)
            .any(|pair| pair[0].coverage.id == pair[1].coverage.id)
        {
            return Err(invalid("A source ID may appear only once in a study."));
        }
        let target = columns
            .iter()
            .position(|column| column.coverage.id == input.target)
            .ok_or_else(|| invalid("Choose a target from the selected sources."))?;
        let forecast_unit = if log_percent {
            "log percent".into()
        } else {
            format!("change in {}", columns[target].coverage.source_unit)
        };
        let plan = input.plan;
        let mut aligned = BTreeMap::new();
        for origin in months(plan.from, plan.through) {
            let mut signals = Vec::with_capacity(columns.len() * 2);
            let mut absent = Vec::new();
            for column in &mut columns {
                column.coverage.examined_months += 1;
                let one = column.change(origin, 1, 2, log_percent);
                let three = column.change(origin, 1, 4, log_percent);
                if let (Some(one), Some(three)) = (one, three) {
                    column.coverage.complete_months += 1;
                    signals.extend([one, three]);
                } else {
                    absent.push(column.coverage.id.clone());
                }
            }
            let outcome = columns[target].change(later(origin, 1), 1, 2, log_percent);
            aligned.insert(
                origin,
                Aligned {
                    signals,
                    absent,
                    outcome,
                },
            );
        }
        let mut calibration = Vec::new();
        let mut evaluation = Vec::new();
        let mut excluded = Vec::new();
        for (from, through, cases) in [
            (
                plan.calibration_from,
                plan.calibration_through,
                &mut calibration,
            ),
            (plan.evaluation_from, plan.through, &mut evaluation),
        ] {
            for origin in months(from, through) {
                let season = columns[target].change(origin, 12, 13, log_percent);
                match forecast(&aligned, origin, target, season) {
                    Ok(case) => cases.push(case),
                    Err(reason) => excluded.push(Exclusion { origin, reason }),
                }
            }
        }
        let sources = columns.into_iter().map(|column| column.coverage).collect();
        let mut report = Self {
            recipe: RECIPE.into(),
            input_sha256: digest(&(RECIPE, &input))?,
            input,
            sources,
            forecast_unit,
            calibration,
            evaluation,
            excluded,
            metrics: Vec::new(),
            comparisons: Vec::new(),
            strongest_calibration: None,
            retrospective_pass: false,
        };
        report.measure();
        Ok(report)
    }

    fn measure(&mut self) {
        if self.calibration.len() < MIN_CALIBRATION || self.evaluation.len() < MIN_EVALUATION {
            return;
        }
        for method in 0..METHODS.len() {
            let mut errors: Vec<_> = self
                .calibration
                .iter()
                .map(|case| error(case, method))
                .collect();
            let calibration_mae = rounded(mean(&errors));
            errors.sort_unstable_by(f64::total_cmp);
            let rank = ((errors.len() + 1) * 9).div_ceil(10).min(errors.len());
            let radius = errors[rank - 1];
            let errors: Vec<_> = self
                .evaluation
                .iter()
                .map(|case| error(case, method))
                .collect();
            self.metrics.push(Metric {
                method,
                calibration_mae,
                mean_absolute_error: rounded(mean(&errors)),
                range_half_width: rounded(radius),
                covered: errors
                    .iter()
                    .filter(|error| **error <= radius + 1e-10)
                    .count(),
            });
        }
        let strongest = self.metrics[..CANDIDATE]
            .iter()
            .min_by(|a, b| a.calibration_mae.total_cmp(&b.calibration_mae))
            .map(|metric| metric.method)
            .expect("four simple methods");
        self.strongest_calibration = Some(strongest);
        let references: BTreeSet<_> = [0, 2, strongest].into_iter().collect();
        self.comparisons = references
            .into_iter()
            .map(|reference| {
                paired_comparison(
                    reference,
                    self.evaluation
                        .iter()
                        .map(|case| (case.origin, error(case, CANDIDATE) - error(case, reference))),
                )
            })
            .collect();
        self.retrospective_pass = self.comparisons.iter().all(|row| row.upper_95 < 0.0)
            && self.metrics[CANDIDATE].covered * 100 >= self.evaluation.len() * 85;
    }

    pub fn replay(&self) -> Result<Self> {
        let verified = Self::fit(self.input.clone())?;
        if &verified != self {
            return Err(invalid("The saved monthly forecast did not reproduce."));
        }
        Ok(verified)
    }

    pub fn summary(&self) -> Value {
        json!({
            "recipe": self.recipe, "input_sha256": self.input_sha256, "target": self.input.target,
            "forecast_unit": self.forecast_unit, "plan": self.input.plan, "sources": self.sources,
            "calibration_dates": self.calibration.len(), "evaluation_dates": self.evaluation.len(),
            "excluded_dates": self.excluded.len(), "methods": METHODS, "metrics": self.metrics,
            "comparisons": self.comparisons, "retrospective_pass": self.retrospective_pass,
        })
    }
}

fn error(case: &Case, method: usize) -> f64 {
    (case.predictions[method] - case.observed).abs()
}

struct Aligned {
    signals: Vec<f64>,
    absent: Vec<String>,
    outcome: Option<f64>,
}

fn forecast(
    aligned: &BTreeMap<NaiveDate, Aligned>,
    origin: NaiveDate,
    target: usize,
    season: Option<f64>,
) -> std::result::Result<Case, Reason> {
    let now = &aligned[&origin];
    if !now.absent.is_empty() {
        return Err(Reason::MissingSignals {
            sources: now.absent.clone(),
        });
    }
    let observed = now.outcome.ok_or(Reason::MissingOutcome)?;
    let season = season.ok_or(Reason::MissingSeason)?;
    // Every label in this range was known by this forecast's cutoff.
    let start = earlier(origin, WINDOW);
    let available = aligned
        .range(start..origin)
        .filter_map(|(&month, row)| Some((month, row, row.outcome?)));
    let training: Vec<_> = available
        .clone()
        .filter(|(_, row, _)| row.absent.is_empty())
        .collect();
    if training.len() < MIN_TRAINING {
        return Err(Reason::InsufficientHistory);
    }
    let changes: Vec<_> = available.map(|(month, _, value)| (month, value)).collect();
    let previous =
        previous_change(&changes, now.signals[target * 2], 1).ok_or(Reason::InsufficientHistory)?;
    let samples: Vec<_> = training
        .iter()
        .map(|(_, row, value)| (row.signals.as_slice(), *value))
        .collect();
    let typical = median(samples.iter().map(|(_, value)| *value).collect());
    let (prediction, splits) = trees::forecast(&samples, &now.signals);
    let latest = training
        .last()
        .expect("required training")
        .0
        .max(changes.last().expect("required baseline history").0);
    Ok(Case {
        origin,
        outcome_known_by: end_of_month(later(origin, 1)),
        latest_training_label: end_of_month(later(latest, 1)),
        training_cases: samples.len(),
        observed,
        predictions: [
            0.0,
            season,
            rounded(previous),
            rounded(typical),
            rounded(prediction),
        ],
        features: now.signals.clone(),
        splits,
    })
}

enum Levels<'a> {
    Published(BTreeMap<NaiveDate, &'a Vintage>),
    Saved(BTreeMap<NaiveDate, Vec<&'a Record>>),
}

struct Column<'a> {
    coverage: Coverage,
    levels: Levels<'a>,
}

impl<'a> Column<'a> {
    fn published(archive: &'a Archive) -> Self {
        let indicator = archive.indicator;
        Self {
            coverage: Coverage {
                id: indicator.code().into(),
                name: indicator.label().into(),
                source_unit: indicator.source_unit().into(),
                complete_months: 0,
                examined_months: 0,
            },
            levels: Levels::Published(
                archive
                    .vintages
                    .iter()
                    .map(|vintage| (vintage.month, vintage))
                    .collect(),
            ),
        }
    }

    fn saved(history: &'a History) -> Self {
        let mut months: BTreeMap<_, Vec<_>> = BTreeMap::new();
        for record in history.records() {
            months
                .entry(record.observation.period.with_day(1).expect("valid month"))
                .or_default()
                .push(record);
        }
        for entries in months.values_mut() {
            entries.sort_unstable_by_key(|record| {
                (record.observation.period, record.observation.revision)
            });
        }
        let source = history.source();
        Self {
            coverage: Coverage {
                id: source.id.clone(),
                name: source.title.clone(),
                source_unit: source.unit.to_string(),
                complete_months: 0,
                examined_months: 0,
            },
            levels: Levels::Saved(months),
        }
    }

    fn level(&self, origin: NaiveDate, lag: u32) -> Option<f64> {
        match &self.levels {
            Levels::Published(vintages) => vintages.get(&origin)?.levels[lag as usize - 1],
            Levels::Saved(months) => {
                let cutoff = end_of_month(origin);
                let record = months
                    .get(&earlier(origin, lag))?
                    .iter()
                    .rev()
                    .find(|row| {
                        row.certified_at <= cutoff
                            && row.observation.known_at(row.first_seen_at, cutoff)
                    })?;
                record.observation.value
            }
        }
    }

    fn change(
        &self,
        origin: NaiveDate,
        end_lag: u32,
        start_lag: u32,
        log_percent: bool,
    ) -> Option<f64> {
        let end = self.level(origin, end_lag)?;
        let start = self.level(origin, start_lag)?;
        let value = if log_percent {
            100.0 * (end / start).ln()
        } else {
            end - start
        };
        (value.abs() <= 1e100).then(|| rounded(value))
    }
}

fn end_of_month(month: NaiveDate) -> DateTime<Utc> {
    later(month, 1)
        .pred_opt()
        .expect("supported month")
        .and_hms_nano_opt(23, 59, 59, 999_999_999)
        .expect("UTC cutoff")
        .and_utc()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::custom_source::{Checked, Format, Source};

    #[test]
    fn workspace_month_uses_the_latest_observation_and_excludes_future_revisions() {
        let source = Source {
            cadence: crate::Cadence::Daily,
            format: Format::Csv,
            rows_path: String::new(),
            select: Default::default(),
            period_field: "date".into(),
            value_field: "rate".into(),
            ..Source::treasury()
        };
        let first = "2024-03-04T12:00:00Z".parse().unwrap();
        let revised = "2024-04-03T12:00:00Z".parse().unwrap();
        let checked = Checked::read(
            source.clone(),
            b"date,rate\n2024-01-31,2\n2024-02-28,3\n2024-02-29,4\n",
            first,
            first,
        )
        .unwrap();
        let (stored, _) = History::accept(None, checked, first).unwrap();
        let checked = Checked::read(
            source,
            b"date,rate\n2024-02-29,8\n2024-03-29,10\n2024-03-30,\n",
            revised,
            revised,
        )
        .unwrap();
        let (stored, _) = History::accept(Some(stored), checked, revised).unwrap();
        let column = Column::saved(&stored);
        let february = "2024-02-01".parse().unwrap();
        let march = "2024-03-01".parse().unwrap();
        let april = "2024-04-01".parse().unwrap();
        assert_eq!(column.level(february, 1), None);
        assert_eq!(column.change(march, 1, 2, false), Some(2.0));
        assert_eq!(column.level(april, 2), Some(8.0));
        assert_eq!(column.level(april, 1), None);
    }
}
