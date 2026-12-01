//! Registered one-week forecast study for the Fed's aggregate primary credit balance.

mod prospective;

use chrono::{DateTime, Datelike, Days, NaiveDate, NaiveTime, TimeZone, Utc, Weekday};
use chrono_tz::America::New_York;
use serde::{Deserialize, Serialize};

use super::{bank_balance, bootstrap_bounds, mean, trees};
use crate::{Result, invalid, primary_credit};

pub use prospective::{
    MAX_RECEIPT_BYTES, MAX_RECEIPTS, ProspectiveReview, VerifiedIssuance, grade, verify_issuance,
};

pub const RECIPE: &str = "discount-window-weekly-1";
pub const FIRST_TARGET: NaiveDate = day(2018, 4, 4);
pub const CALIBRATION_FROM: NaiveDate = day(2022, 1, 1);
pub const CALIBRATION_THROUGH: NaiveDate = day(2023, 12, 31);
pub const EVALUATION_FROM: NaiveDate = day(2024, 1, 3);
pub const EVALUATION_THROUGH: NaiveDate = day(2026, 10, 28);
pub const FIRST_PROSPECTIVE: NaiveDate = day(2026, 12, 2);
const WINDOW: Days = Days::new(156 * 7);
const MIN_CASES: usize = 78;
const CANDIDATE: usize = 4;

const fn day(year: i32, month: u32, day: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(year, month, day).expect("fixed study date")
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Method {
    CarryForward,
    PreviousMove,
    AutoregressionReference,
    CreditOnlyTrees,
    BalanceSheetTrees,
}

const METHODS: [Method; 5] = [
    Method::CarryForward,
    Method::PreviousMove,
    Method::AutoregressionReference,
    Method::CreditOnlyTrees,
    Method::BalanceSheetTrees,
];

#[derive(Serialize)]
pub struct Study<'a> {
    pub recipe: &'static str,
    pub credit_archive_sha256: &'a str,
    pub bank_archive_sha256: &'a str,
    pub calibration_weeks: usize,
    pub evaluation_weeks: usize,
    pub evaluation_surges: usize,
    pub surge_episodes: usize,
    pub methods: [Metrics; 5],
    pub paired_errors: [PairedError; 4],
    pub retrospective_gate: bool,
    pub gates: Gates,
    pub excluded: Vec<Excluded>,
    pub weeks: Vec<HistoricalWeek<'a>>,
}

#[derive(Serialize)]
pub struct Gates {
    pub minimum_episodes: bool,
    pub range_coverage: bool,
    pub paired_error: bool,
    pub surge_ranking: bool,
    pub quiet_week_alerts: bool,
}

impl Gates {
    fn passed(&self) -> bool {
        self.minimum_episodes
            && self.range_coverage
            && self.paired_error
            && self.surge_ranking
            && self.quiet_week_alerts
    }
}

#[derive(Serialize)]
pub struct Metrics {
    pub method: Method,
    pub mean_absolute_error_usd_billions: f64,
    pub log_range_half_width: f64,
    pub range_covered: usize,
    pub mean_range_width_usd_billions: f64,
    pub average_precision: Option<f64>,
    pub correctly_flagged: usize,
    pub false_alerts: usize,
}

#[derive(Serialize)]
pub struct PairedError {
    pub reference: Method,
    pub mean_difference_usd_billions: f64,
    pub lower_95_usd_billions: f64,
    pub upper_95_usd_billions: f64,
}

#[derive(Serialize)]
pub struct Excluded {
    pub target_wednesday: NaiveDate,
    pub reason: Reason,
}

#[derive(Clone, Copy, Debug, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Reason {
    CreditOutcomeMissing,
    PriorCreditMissing,
    PriorCreditNotPublic,
    BankReleaseMissing,
    LatestBankWeekTooOld,
    InsufficientTrainingHistory,
}

#[derive(Serialize)]
pub struct HistoricalWeek<'a> {
    #[serde(flatten)]
    pub forecast: Forecast<'a>,
    pub observed_usd_billions: f64,
    pub observed_surge: bool,
    pub outcome_public_by: DateTime<Utc>,
    pub outcome_source_sha256: &'a str,
}

#[derive(Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ProspectiveReceipt<'a> {
    pub recipe: &'a str,
    pub issued_at: DateTime<Utc>,
    pub credit_archive_sha256: &'a str,
    pub bank_archive_sha256: &'a str,
    pub calibration_weeks: usize,
    #[serde(borrow)]
    pub forecast: Forecast<'a>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Forecast<'a> {
    pub target_wednesday: NaiveDate,
    pub cutoff: DateTime<Utc>,
    pub training_weeks: usize,
    pub previous_usd_billions: f64,
    #[serde(borrow)]
    pub credit_input_sha256: [&'a str; 2],
    pub bank_input_sha256: &'a str,
    pub bank_cover_date: NaiveDate,
    pub bank_listed_on: NaiveDate,
    pub bank_latest_week: NaiveDate,
    pub balance_sheet_tree_splits: [u32; 6],
    pub predictions: [Prediction; 5],
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Prediction {
    pub method: Method,
    pub usd_billions: f64,
    pub log_level_before_clamp: f64,
    pub range_usd_billions: Option<[f64; 2]>,
    pub surge_flag: bool,
}

pub fn study<'a>(
    credit: &'a primary_credit::Archive,
    banks: &'a bank_balance::Archive,
) -> Result<Study<'a>> {
    credit.validate()?;
    banks.validate()?;
    let (rows, mut excluded) = rows(credit, banks, EVALUATION_THROUGH);
    let raw = rolling(&rows, FIRST_TARGET, EVALUATION_THROUGH, &mut excluded);
    let (calibration_weeks, radii) = calibrated(&raw)?;
    excluded.sort_unstable_by_key(|week| week.target_wednesday);
    let weeks: Vec<_> = raw
        .iter()
        .map(|case| HistoricalWeek {
            forecast: case.fit.forecast(
                case.row.inputs,
                (case.row.inputs.target >= EVALUATION_FROM).then_some(radii),
            ),
            observed_usd_billions: billions(case.row.outcome.usd_millions),
            observed_surge: case.row.surge(),
            outcome_public_by: case.row.outcome.public_by(),
            outcome_source_sha256: &case.row.outcome.source_sha256,
        })
        .collect();
    let evaluation = weeks.partition_point(|week| week.forecast.target_wednesday < EVALUATION_FROM);
    let scored = &weeks[evaluation..];
    if scored.is_empty() {
        return Err(invalid(
            "The archives do not contain a matched evaluation week.",
        ));
    }
    let evaluation_weeks = scored.len();
    let evaluation_surges = scored.iter().filter(|week| week.observed_surge).count();
    let surge_episodes = episodes(scored);
    let methods =
        std::array::from_fn(|index| metrics(scored, index, radii[index], evaluation_surges));
    let paired_errors = std::array::from_fn(|index| paired(scored, index));
    let gates = comparison_gates(
        evaluation_weeks,
        evaluation_surges,
        surge_episodes,
        &methods,
        Some(&paired_errors),
    );
    let retrospective_gate = gates.passed();
    Ok(Study {
        recipe: RECIPE,
        credit_archive_sha256: &credit.input_sha256,
        bank_archive_sha256: &banks.input_sha256,
        calibration_weeks,
        evaluation_weeks,
        evaluation_surges,
        surge_episodes,
        methods,
        paired_errors,
        retrospective_gate,
        gates,
        excluded,
        weeks,
    })
}

pub fn issue<'a>(
    credit: &'a primary_credit::Archive,
    banks: &'a bank_balance::Archive,
    target: NaiveDate,
    issued_at: DateTime<Utc>,
) -> Result<ProspectiveReceipt<'a>> {
    Ok(issue_with_ranges(credit, banks, target, issued_at)?.0)
}

fn issue_with_ranges<'a>(
    credit: &'a primary_credit::Archive,
    banks: &'a bank_balance::Archive,
    target: NaiveDate,
    issued_at: DateTime<Utc>,
) -> Result<(ProspectiveReceipt<'a>, [f64; 5])> {
    if target.weekday() != Weekday::Wed
        || target < FIRST_PROSPECTIVE
        || target.year() > 9999
        || issued_at < cutoff(target)
        || issued_at >= eastern_midnight(target)
    {
        return Err(invalid(
            "Record a prospective forecast on Tuesday in New York before its target Wednesday begins.",
        ));
    }
    credit.validate()?;
    banks.validate()?;
    if credit
        .releases
        .iter()
        .any(|item| item.retrieved_at > issued_at)
        || banks
            .releases
            .iter()
            .any(|item| item.retrieved_at > issued_at)
    {
        return Err(invalid(
            "The source archives contain copies obtained after issuance.",
        ));
    }
    if credit
        .releases
        .iter()
        .any(|item| item.observed_on >= target)
        || banks
            .releases
            .iter()
            .any(|item| item.latest.week_ending >= target)
    {
        return Err(invalid(
            "The source archives already include data from the target week or later.",
        ));
    }
    let (rows, mut excluded) = rows(credit, banks, target - Days::new(7));
    let raw = rolling(&rows, CALIBRATION_FROM, CALIBRATION_THROUGH, &mut excluded);
    let (calibration_weeks, radii) = calibrated(&raw)?;
    let inputs = inputs(credit, banks, target).map_err(|reason| {
        invalid(format!(
            "The source archives cannot support issuance for {target} ({reason:?})."
        ))
    })?;
    let estimate = fit(inputs, &rows)
        .ok_or_else(|| invalid("At least 78 complete training weeks are required."))?;
    Ok((
        ProspectiveReceipt {
            recipe: RECIPE,
            issued_at,
            credit_archive_sha256: &credit.input_sha256,
            bank_archive_sha256: &banks.input_sha256,
            calibration_weeks,
            forecast: estimate.forecast(inputs, Some(radii)),
        },
        radii,
    ))
}

#[derive(Clone, Copy)]
struct Inputs<'a> {
    target: NaiveDate,
    cutoff: DateTime<Utc>,
    previous: &'a primary_credit::Release,
    earlier: &'a primary_credit::Release,
    banks: &'a bank_balance::Release,
}

impl Inputs<'_> {
    fn signals(self) -> [f64; 6] {
        let previous = credit_log(self.previous.usd_millions);
        let recent = &self.banks.latest;
        let older = &self.banks.previous;
        let ratio = |latest: u32, previous: u32| f64::from(latest) / f64::from(previous);
        let change = |latest, previous| 100.0 * ratio(latest, previous).ln();
        [
            previous,
            previous - credit_log(self.earlier.usd_millions),
            change(recent.cash_assets_usd_100m, older.cash_assets_usd_100m),
            change(recent.deposits_usd_100m, older.deposits_usd_100m),
            change(recent.borrowings_usd_100m, older.borrowings_usd_100m),
            100.0 * ratio(recent.cash_assets_usd_100m, recent.deposits_usd_100m),
        ]
    }
}

#[derive(Clone, Copy)]
struct Row<'a> {
    inputs: Inputs<'a>,
    outcome: &'a primary_credit::Release,
}

impl Row<'_> {
    fn surge(&self) -> bool {
        is_surge(self.inputs.previous.usd_millions, self.outcome.usd_millions)
    }
}

fn is_surge(prior: i64, outcome: i64) -> bool {
    let delta = outcome - prior;
    delta >= 2_000 && i128::from(delta) * 4 >= i128::from(prior)
}

fn eastern_midnight(date: NaiveDate) -> DateTime<Utc> {
    New_York
        .from_local_datetime(&date.and_time(NaiveTime::MIN))
        .single()
        .expect("midnight in New York")
        .to_utc()
}

fn cutoff(target: NaiveDate) -> DateTime<Utc> {
    eastern_midnight(target.pred_opt().expect("valid study Wednesday"))
}

fn credit_on(credit: &primary_credit::Archive, day: NaiveDate) -> Option<&primary_credit::Release> {
    let index = credit
        .releases
        .binary_search_by_key(&day, |item| item.observed_on)
        .ok()?;
    credit.releases.get(index)
}

fn inputs<'a>(
    credit: &'a primary_credit::Archive,
    banks: &'a bank_balance::Archive,
    target: NaiveDate,
) -> std::result::Result<Inputs<'a>, Reason> {
    let cutoff = cutoff(target);
    let previous = credit_on(credit, target - Days::new(7)).ok_or(Reason::PriorCreditMissing)?;
    let earlier = credit_on(credit, target - Days::new(14)).ok_or(Reason::PriorCreditMissing)?;
    if previous.public_by() > cutoff || earlier.public_by() > cutoff {
        return Err(Reason::PriorCreditNotPublic);
    }
    let banks = banks
        .releases
        .iter()
        .filter(|release| release.public_by() <= cutoff)
        .max_by_key(|release| (release.availability_date(), release.listed_on))
        .ok_or(Reason::BankReleaseMissing)?;
    if !(2..=21).contains(&(target - banks.latest.week_ending).num_days()) {
        return Err(Reason::LatestBankWeekTooOld);
    }
    Ok(Inputs {
        target,
        cutoff,
        previous,
        earlier,
        banks,
    })
}

fn rows<'a>(
    credit: &'a primary_credit::Archive,
    banks: &'a bank_balance::Archive,
    through: NaiveDate,
) -> (Vec<Row<'a>>, Vec<Excluded>) {
    let mut rows = Vec::new();
    let mut excluded = Vec::new();
    for target in FIRST_TARGET
        .iter_weeks()
        .take_while(|&target| target <= through)
    {
        let result = credit_on(credit, target)
            .ok_or(Reason::CreditOutcomeMissing)
            .and_then(|outcome| {
                let inputs = inputs(credit, banks, target)?;
                Ok(Row { inputs, outcome })
            });
        match result {
            Ok(row) => rows.push(row),
            Err(reason) => excluded.push(Excluded {
                target_wednesday: target,
                reason,
            }),
        }
    }
    (rows, excluded)
}

struct Case<'a> {
    row: Row<'a>,
    fit: Fit,
}

fn rolling<'a>(
    rows: &[Row<'a>],
    from: NaiveDate,
    through: NaiveDate,
    excluded: &mut Vec<Excluded>,
) -> Vec<Case<'a>> {
    rows.iter()
        .enumerate()
        .filter(|(_, row)| (from..=through).contains(&row.inputs.target))
        .filter_map(|(index, row)| match fit(row.inputs, &rows[..index]) {
            Some(fit) => Some(Case { row: *row, fit }),
            None => {
                excluded.push(Excluded {
                    target_wednesday: row.inputs.target,
                    reason: Reason::InsufficientTrainingHistory,
                });
                None
            }
        })
        .collect()
}

struct Fit {
    log_levels: [f64; 5],
    training_weeks: usize,
    balance_sheet_tree_splits: [u32; 6],
}

impl Fit {
    fn forecast<'a>(&self, inputs: Inputs<'a>, radii: Option<[f64; 5]>) -> Forecast<'a> {
        let previous_usd_billions = billions(inputs.previous.usd_millions);
        Forecast {
            target_wednesday: inputs.target,
            cutoff: inputs.cutoff,
            training_weeks: self.training_weeks,
            previous_usd_billions,
            credit_input_sha256: [
                &inputs.previous.source_sha256,
                &inputs.earlier.source_sha256,
            ],
            bank_input_sha256: &inputs.banks.source_sha256,
            bank_cover_date: inputs.banks.cover_date,
            bank_listed_on: inputs.banks.listed_on,
            bank_latest_week: inputs.banks.latest.week_ending,
            balance_sheet_tree_splits: self.balance_sheet_tree_splits,
            predictions: std::array::from_fn(|index| {
                let log_level = self.log_levels[index];
                let usd_billions = if log_level == self.log_levels[0] {
                    previous_usd_billions
                } else {
                    level(log_level)
                };
                Prediction {
                    method: METHODS[index],
                    usd_billions,
                    log_level_before_clamp: log_level,
                    range_usd_billions: radii.map(|radii| {
                        [
                            level(log_level - radii[index]),
                            level(log_level + radii[index]),
                        ]
                    }),
                    surge_flag: usd_billions - previous_usd_billions
                        >= 2.0_f64.max(0.25 * previous_usd_billions),
                }
            }),
        }
    }
}

fn fit(inputs: Inputs<'_>, history: &[Row<'_>]) -> Option<Fit> {
    let first = inputs.target - WINDOW;
    let index = history.partition_point(|row| row.inputs.target < first);
    let examples: Vec<_> = history[index..]
        .iter()
        .filter(|row| row.outcome.public_by() <= inputs.cutoff)
        .map(|row| {
            let features = row.inputs.signals();
            (features, credit_log(row.outcome.usd_millions) - features[0])
        })
        .collect();
    if examples.len() < MIN_CASES {
        return None;
    }
    let signal = inputs.signals();
    let prior = signal[0];
    let narrow: Vec<_> = examples
        .iter()
        .map(|(feature, change)| (&feature[..2], *change))
        .collect();
    let broad: Vec<_> = examples
        .iter()
        .map(|(feature, change)| (feature.as_slice(), *change))
        .collect();
    let credit_only = trees::forecast(&narrow, &signal[..2]).0;
    let (balance_sheet, splits) = trees::forecast(&broad, &signal);
    Some(Fit {
        log_levels: [
            prior,
            prior + signal[1],
            autoregression(&examples, prior),
            prior + credit_only,
            prior + balance_sheet,
        ],
        training_weeks: examples.len(),
        balance_sheet_tree_splits: splits.try_into().expect("one split count per input"),
    })
}

fn autoregression(examples: &[([f64; 6], f64)], prior: f64) -> f64 {
    let count = examples.len() as f64;
    let x_mean = examples.iter().map(|(feature, _)| feature[0]).sum::<f64>() / count;
    let y_mean = examples
        .iter()
        .map(|(feature, change)| feature[0] + change)
        .sum::<f64>()
        / count;
    let (cov, var) = examples
        .iter()
        .fold((0.0, 0.0), |(cov, var), (feature, change)| {
            let dx = feature[0] - x_mean;
            (cov + dx * (feature[0] + change - y_mean), var + dx * dx)
        });
    let slope = if var > 0.0 {
        (cov / var).clamp(0.0, 0.98)
    } else {
        0.0
    };
    y_mean + slope * (prior - x_mean)
}

fn calibrated(raw: &[Case<'_>]) -> Result<(usize, [f64; 5])> {
    let calibration: Vec<_> = raw
        .iter()
        .filter(|case| (CALIBRATION_FROM..=CALIBRATION_THROUGH).contains(&case.row.inputs.target))
        .collect();
    if calibration.len() < MIN_CASES {
        return Err(invalid(
            "The 2022–2023 range check needs at least 78 matched weeks.",
        ));
    }
    let rank = ((calibration.len() + 1) * 9).div_ceil(10);
    let radii = std::array::from_fn(|method| {
        let mut errors: Vec<_> = calibration
            .iter()
            .map(|case| {
                (credit_log(case.row.outcome.usd_millions) - case.fit.log_levels[method]).abs()
            })
            .collect();
        *errors.select_nth_unstable_by(rank - 1, f64::total_cmp).1
    });
    Ok((calibration.len(), radii))
}

fn episodes(scored: &[HistoricalWeek<'_>]) -> usize {
    let mut previous = None;
    let mut episodes = 0;
    for week in scored.iter().filter(|week| week.observed_surge) {
        let target = week.forecast.target_wednesday;
        episodes += usize::from(previous != Some(target - Days::new(7)));
        previous = Some(target);
    }
    episodes
}

fn metrics(scored: &[HistoricalWeek<'_>], method: usize, radius: f64, surges: usize) -> Metrics {
    let mut width = 0.0;
    let mut covered = 0;
    let mut correctly_flagged = 0;
    let mut false_alerts = 0;
    let mut ranking = Vec::with_capacity(scored.len());
    let mut absolute_error = 0.0;
    for week in scored {
        let estimate = &week.forecast.predictions[method];
        let [low, high] = estimate
            .range_usd_billions
            .expect("only evaluation weeks are scored for coverage");
        width += high - low;
        covered += usize::from(within_range(week.observed_usd_billions, [low, high]));
        correctly_flagged += usize::from(estimate.surge_flag && week.observed_surge);
        false_alerts += usize::from(estimate.surge_flag && !week.observed_surge);
        ranking.push((
            estimate.usd_billions - week.forecast.previous_usd_billions,
            week.observed_surge,
        ));
        absolute_error += (estimate.usd_billions - week.observed_usd_billions).abs();
    }
    Metrics {
        method: METHODS[method],
        mean_absolute_error_usd_billions: absolute_error / scored.len() as f64,
        log_range_half_width: radius,
        range_covered: covered,
        mean_range_width_usd_billions: width / scored.len() as f64,
        average_precision: (surges > 0).then(|| average_precision(&mut ranking, surges)),
        correctly_flagged,
        false_alerts,
    }
}

fn within_range(observed: f64, [low, high]: [f64; 2]) -> bool {
    observed >= low - 1.0e-10 && observed <= high + 1.0e-10
}

fn comparison_gates(
    weeks: usize,
    surges: usize,
    episodes: usize,
    methods: &[Metrics; 5],
    paired_errors: Option<&[PairedError; 4]>,
) -> Gates {
    let candidate = &methods[CANDIDATE];
    let quiet = weeks - surges;
    Gates {
        minimum_episodes: episodes >= 8,
        range_coverage: candidate.range_covered * 100 >= weeks * 85,
        paired_error: paired_errors.is_some_and(|errors| {
            [0, 2, 3]
                .iter()
                .all(|&index| errors[index].upper_95_usd_billions < 0.0)
        }),
        surge_ranking: candidate.average_precision.is_some_and(|precision| {
            methods[..CANDIDATE].iter().all(|method| {
                method
                    .average_precision
                    .is_some_and(|reference| precision > reference)
            })
        }),
        quiet_week_alerts: quiet > 0 && candidate.false_alerts * 52 <= 4 * quiet,
    }
}

fn average_precision(ranked: &mut [(f64, bool)], positives: usize) -> f64 {
    ranked.sort_unstable_by(|left, right| right.0.total_cmp(&left.0));
    let mut correct = 0;
    let mut total = 0;
    let mut precision = 0.0;
    for ties in ranked.chunk_by(|left, right| left.0 == right.0) {
        let hits = ties.iter().filter(|(_, surge)| *surge).count();
        correct += hits;
        total += ties.len();
        precision += (hits as f64 / positives as f64) * (correct as f64 / total as f64);
    }
    precision
}

fn paired(scored: &[HistoricalWeek<'_>], reference: usize) -> PairedError {
    let differences: Vec<_> = scored
        .iter()
        .map(|week| {
            let errors = |method: usize| {
                (week.forecast.predictions[method].usd_billions - week.observed_usd_billions).abs()
            };
            errors(CANDIDATE) - errors(reference)
        })
        .collect();
    let blocks: Vec<_> = differences
        .chunks(6)
        .map(|block| (block.iter().sum(), block.len()))
        .collect();
    let (lower_95, upper_95) = bootstrap_bounds(&blocks);
    PairedError {
        reference: METHODS[reference],
        mean_difference_usd_billions: mean(&differences),
        lower_95_usd_billions: lower_95,
        upper_95_usd_billions: upper_95,
    }
}

fn billions(usd_millions: i64) -> f64 {
    usd_millions as f64 / 1_000.0
}

fn credit_log(usd_millions: i64) -> f64 {
    billions(usd_millions).ln_1p()
}

fn level(log_balance: f64) -> f64 {
    log_balance.exp_m1().max(0.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cutoff_tracks_new_york_daylight_saving() {
        assert_eq!(
            cutoff(day(2023, 3, 8)).to_rfc3339(),
            "2023-03-07T05:00:00+00:00"
        );
        assert_eq!(
            cutoff(day(2023, 3, 15)).to_rfc3339(),
            "2023-03-14T04:00:00+00:00"
        );
    }

    #[test]
    fn average_precision_handles_equal_scores_as_one_threshold() {
        let mut ranking = [(2.0, true), (2.0, false), (0.0, true), (1.0, false)];
        assert_eq!(average_precision(&mut ranking, 2), 0.5);
        let mut equally_ranked = [(0.0, false), (0.0, true), (0.0, false)];
        assert_eq!(average_precision(&mut equally_ranked, 1), 1.0 / 3.0);
    }
}
