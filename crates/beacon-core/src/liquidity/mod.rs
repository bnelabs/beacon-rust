//! Retrospective detection of unusual daily wholesale funding conditions.
pub mod isolation;
mod patterns;
pub mod repo;
pub mod shock;
mod sources;
mod sterling;
pub mod weekly;

pub use patterns::{PatternCounts, PatternFit, PatternReview, PatternScore};
use sources::Signal;
pub use sources::{Batch, Part, PublishedCopy, Request, Source, plan};
pub use sterling::SONIA_ATTRIBUTION;

use crate::{Result, digest, invalid};
use chrono::{Datelike, NaiveDate};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeSet, VecDeque};

pub const RECIPE: &str = "funding-models-3.0.0";
const REPO_REPORT_RECIPE: &str = "funding-models-3.1.0";
pub const PATTERN_RECIPE: &str = "funding-neighbors-2.0.0";
const DAILY_RECIPE: &str = "funding-neighbors-1.0.0";
const TRAIN: usize = 252;
const CALIBRATE: usize = 60;
const VOLUME_HISTORY: usize = 20;
const NEIGHBORS: usize = 8;
const ALERT_QUANTILE_PER_THOUSAND: usize = 975;

#[derive(Clone, Copy, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Market {
    Us,
    EuroArea,
    UnitedKingdom,
}

impl Market {
    fn first_day(self) -> NaiveDate {
        match self {
            Self::Us => date(2018, 4, 3),
            Self::EuroArea => date(2019, 10, 1),
            Self::UnitedKingdom => date(2018, 4, 23),
        }
    }
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Selection {
    pub from: NaiveDate,
    pub through: NaiveDate,
    pub markets: Vec<Market>,
}

impl Selection {
    fn validate(&self) -> Result<()> {
        if self.from < date(2018, 4, 3)
            || self.through < self.from
            || self.through.year() - self.from.year() > 11
            || self.markets.is_empty()
            || self.markets.len() > 3
            || self.markets.iter().collect::<BTreeSet<_>>().len() != self.markets.len()
        {
            return Err(invalid(
                "Choose one or more distinct markets and dates in up to 12 calendar years, starting April 2018 or later.",
            ));
        }
        Ok(())
    }
}

fn date(year: i32, month: u32, day: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(year, month, day).expect("valid calendar day")
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Input {
    pub selection: Selection,
    pub batches: Vec<Batch>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repo_balances: Option<[repo::Batch; 2]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub requested_coverage: Option<RequestedCoverage>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct RequestedCoverage {
    pub markets: Vec<Market>,
    pub include_us_repo_balances: bool,
}

impl Input {
    fn validate(&self) -> Result<()> {
        let expected: BTreeSet<_> = plan(&self.selection)?
            .into_iter()
            .map(|request| request.part)
            .collect();
        let received: BTreeSet<_> = self.batches.iter().map(|batch| batch.part).collect();
        if received != expected || received.len() != self.batches.len() {
            return Err(invalid(
                "Complete every requested funding source and date range before training.",
            ));
        }
        for batch in &self.batches {
            batch.validate()?;
        }
        if let Some(scope) = &self.requested_coverage {
            let requested = Selection {
                markets: scope.markets.clone(),
                ..self.selection.clone()
            };
            requested.validate()?;
            if scope.include_us_repo_balances {
                repo::plan(&requested)?;
            }
            let has_repo = self.repo_balances.is_some();
            if !self
                .selection
                .markets
                .iter()
                .all(|market| scope.markets.contains(market))
                || has_repo && !scope.include_us_repo_balances
                || self.selection.markets.len() == scope.markets.len()
                    && has_repo == scope.include_us_repo_balances
            {
                return Err(invalid(
                    "The fitted funding coverage must be a smaller part of the recorded request.",
                ));
            }
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Report {
    pub recipe: String,
    pub input_sha256: String,
    pub input: Input,
    pub markets: Vec<MarketResult>,
    pub episodes: Vec<EpisodeResult>,
}

impl Report {
    pub fn fit(input: Input) -> Result<Self> {
        let recipe = if input.repo_balances.is_some() {
            REPO_REPORT_RECIPE
        } else {
            RECIPE
        };
        Self::fit_for_recipe(input, recipe)
    }

    fn fit_for_recipe(mut input: Input, recipe: &str) -> Result<Self> {
        input.validate()?;
        if let Some(batches) = &input.repo_balances {
            repo::validate_selection(&input.selection, batches)?;
        }
        input.selection.markets.sort_unstable();
        if let Some(scope) = &mut input.requested_coverage {
            scope.markets.sort_unstable();
        }
        input.batches.sort_by_key(|batch| batch.part);
        let markets: Vec<_> = input
            .selection
            .markets
            .iter()
            .map(|&market| fit_market(market, &input, recipe))
            .collect::<Result<_>>()?;
        let episodes = episodes(&markets);
        Ok(Self {
            recipe: recipe.into(),
            input_sha256: digest(&input)?,
            input,
            markets,
            episodes,
        })
    }

    pub fn replay(&self) -> Result<Self> {
        if !matches!(
            self.recipe.as_str(),
            REPO_REPORT_RECIPE | RECIPE | PATTERN_RECIPE | DAILY_RECIPE
        ) || (self.recipe == REPO_REPORT_RECIPE) != self.input.repo_balances.is_some()
            || (matches!(self.recipe.as_str(), PATTERN_RECIPE | DAILY_RECIPE)
                && self
                    .input
                    .selection
                    .markets
                    .contains(&Market::UnitedKingdom))
            || digest(&self.input)? != self.input_sha256
        {
            return Err(invalid(
                "The liquidity model version or input checksum differs from the saved report.",
            ));
        }
        let verified = Self::fit_for_recipe(self.input.clone(), &self.recipe)?;
        if &verified != self {
            return Err(invalid("The saved liquidity result did not reproduce."));
        }
        Ok(verified)
    }
}

#[derive(Debug, Serialize)]
pub struct Explanation {
    pub market: Market,
    pub day: NaiveDate,
    pub score: f64,
    pub alert: bool,
    pub alert_above: f64,
    pub signal_count: usize,
    pub training_from: NaiveDate,
    pub training_through: NaiveDate,
    pub threshold_from: NaiveDate,
    pub threshold_through: NaiveDate,
    pub neighbors: Vec<Neighbor>,
}

#[derive(Debug, Serialize)]
pub struct Neighbor {
    pub day: NaiveDate,
    pub distance: f64,
}

/// Reconstruct just the fit used for this date from the normalized provider data.
pub fn explain(input: &Input, market: Market, day: NaiveDate) -> Result<Explanation> {
    input.validate()?;
    if !input.selection.markets.contains(&market) {
        return Err(invalid("This market is outside the report."));
    }
    let MarketHistory { ready, .. } = prepare_market(market, &input.batches);
    let index = ready
        .binary_search_by_key(&day, |session| session.day)
        .ok()
        .filter(|&index| index >= TRAIN + CALIBRATE)
        .ok_or_else(|| invalid("This date has no score to explain."))?;
    let first = ready
        .partition_point(|session| {
            (session.day.year(), session.day.month()) < (day.year(), day.month())
        })
        .max(TRAIN + CALIBRATE);
    let history = &ready[first - TRAIN - CALIBRATE..first];
    let features = features(market);
    let model = Model::fit(&features, history);
    let point = deviations(&model.scales, &ready[index].values);
    let mut matches: Vec<_> = model
        .training
        .iter()
        .zip(history)
        .map(|(values, session)| (squared_distance(values, &point), session.day))
        .collect();
    matches.sort_unstable_by(|left, right| {
        left.0
            .total_cmp(&right.0)
            .then_with(|| left.1.cmp(&right.1))
    });
    let neighbors = matches
        .into_iter()
        .take(NEIGHBORS)
        .map(|(squared, day)| Neighbor {
            day,
            distance: rounded((squared / point.len() as f64).sqrt()),
        })
        .collect();
    let score = model.score(&point);
    Ok(Explanation {
        market,
        day,
        score,
        alert: score > model.threshold,
        alert_above: model.threshold,
        signal_count: features.len(),
        training_from: history[0].day,
        training_through: history[TRAIN - 1].day,
        threshold_from: history[TRAIN].day,
        threshold_through: history[TRAIN + CALIBRATE - 1].day,
        neighbors,
    })
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct Feature {
    pub label: String,
    pub unit: String,
    pub minimum_scale: f64,
}

fn features(market: Market) -> Vec<Feature> {
    let descriptions: &[(&str, &str, f64)] = match market {
        Market::Us => &[
            (
                "Secured borrowing premium (SOFR minus federal funds rate)",
                "bp",
                1.0,
            ),
            (
                "Spread between expensive and cheaper repo trades",
                "bp",
                1.0,
            ),
            ("Spread between broad and tri-party repo rates", "bp", 1.0),
            (
                "Wholesale bank funding premium (OBFR minus federal funds rate)",
                "bp",
                1.0,
            ),
            ("Repo trading volume versus its recent median", "%", 5.0),
            (
                "Spread between expensive and cheaper federal funds trades",
                "bp",
                1.0,
            ),
        ],
        Market::EuroArea => &[
            (
                "Bank funding premium (€STR minus ECB deposit rate)",
                "bp",
                1.0,
            ),
            (
                "Spread within the middle half of overnight trades",
                "bp",
                1.0,
            ),
            (
                "Overnight trading volume versus its recent median",
                "%",
                5.0,
            ),
            ("Active reporting banks", "banks", 2.0),
            ("Share of trades by the five largest participants", "%", 2.0),
        ],
        Market::UnitedKingdom => &[
            (
                "Overnight borrowing premium (SONIA minus Bank Rate)",
                "bp",
                1.0,
            ),
            (
                "Spread within the middle half of overnight trades",
                "bp",
                1.0,
            ),
            (
                "Extra rate at the expensive end of overnight trades",
                "bp",
                1.0,
            ),
            (
                "Rate discount at the cheaper end of overnight trades",
                "bp",
                1.0,
            ),
            (
                "Overnight trading volume versus its recent median",
                "%",
                5.0,
            ),
        ],
    };
    descriptions
        .iter()
        .map(|&(label, unit, minimum_scale)| Feature {
            label: label.into(),
            unit: unit.into(),
            minimum_scale,
        })
        .collect()
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct MarketResult {
    pub market: Market,
    pub features: Vec<Feature>,
    pub source_fields: usize,
    pub withheld_fields: usize,
    pub observations_before_first_score: usize,
    pub excluded: Vec<Exclusion>,
    pub fits: Vec<FitWindow>,
    pub sessions: Vec<Session>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub patterns: Option<PatternReview>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub isolation: Option<isolation::Review>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repo_comparison: Option<repo::Comparison>,
}

impl MarketResult {
    pub fn isolation_counts(
        &self,
        dates: std::ops::RangeInclusive<NaiveDate>,
    ) -> Option<isolation::Counts> {
        Some(
            self.isolation
                .as_ref()?
                .count(self.patterns.as_ref()?, dates),
        )
    }
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct FitWindow {
    pub training_from: NaiveDate,
    pub training_through: NaiveDate,
    pub calibration_from: NaiveDate,
    pub calibration_through: NaiveDate,
    pub first_score: NaiveDate,
    pub last_score: NaiveDate,
    pub threshold: f64,
    pub rate_threshold: f64,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct Session {
    pub day: NaiveDate,
    pub fit: usize,
    pub score: f64,
    pub alert: bool,
    pub spread_only_alert: bool,
    pub quarter_end: bool,
    pub values: Vec<f64>,
    pub deviations: Vec<f64>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct Exclusion {
    pub day: NaiveDate,
    pub reason: ExclusionReason,
    pub missing: Vec<Signal>,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ExclusionReason {
    Missing,
    Contingency,
    UnorderedRates,
}

#[derive(Clone)]
struct SessionValues {
    day: NaiveDate,
    values: Vec<f64>,
}

struct MarketHistory {
    source_fields: usize,
    withheld_fields: usize,
    context_days: usize,
    excluded: Vec<Exclusion>,
    ready: Vec<SessionValues>,
}

fn prepare_market(market: Market, batches: &[Batch]) -> MarketHistory {
    use Signal::*;
    let days = sources::group(batches, market);
    let (mut source_fields, mut withheld_fields) = (0, 0);
    let mut volume_history = VecDeque::new();
    let mut ready = Vec::new();
    let mut excluded = Vec::new();
    let mut context_days = 0;
    let required: &[Signal] = match market {
        Market::Us => &[Sofr, SofrTail, SofrVolume, Tgcr, Effr, EffrTail, Obfr],
        Market::EuroArea => &[
            Estr,
            EstrP25,
            EstrP75,
            EstrVolume,
            EstrBanks,
            EstrConcentration,
            EstrContingency,
            EcbDeposit,
        ],
        Market::UnitedKingdom => Source::Sterling.signals(),
    };
    for (day, signals) in days {
        let sterling_fallback = market == Market::UnitedKingdom
            && signals.get(&SoniaVolume).copied().flatten() == Some(0.0);
        let unavailable = |signal: Signal| {
            signals.get(&signal).copied().flatten().is_none()
                || (sterling_fallback
                    && matches!(
                        signal,
                        SoniaP10 | SoniaP25 | SoniaP75 | SoniaP90 | SoniaVolume
                    ))
        };
        source_fields += signals.len();
        withheld_fields += signals
            .keys()
            .filter(|&&signal| unavailable(signal))
            .count();
        if market == Market::EuroArea && signals.keys().all(|signal| *signal == EcbDeposit) {
            continue;
        }
        let missing = required
            .iter()
            .copied()
            .filter(|&signal| unavailable(signal))
            .collect::<Vec<_>>();
        let get = |signal: Signal| signals[&signal].expect("required signal was verified");
        let exclusion = if sterling_fallback
            || (market == Market::EuroArea && missing.is_empty() && get(EstrContingency) == 1.0)
        {
            Some(ExclusionReason::Contingency)
        } else if !missing.is_empty() {
            Some(ExclusionReason::Missing)
        } else if (market == Market::EuroArea && get(EstrP75) < get(EstrP25))
            || (market == Market::UnitedKingdom
                && [SoniaP10, SoniaP25, SoniaP75, SoniaP90]
                    .windows(2)
                    .any(|pair| get(pair[0]) > get(pair[1])))
        {
            Some(ExclusionReason::UnorderedRates)
        } else {
            None
        };
        if let Some(reason) = exclusion {
            excluded.push(Exclusion {
                day,
                reason,
                missing,
            });
            continue;
        }
        let volume = get(match market {
            Market::Us => SofrVolume,
            Market::EuroArea => EstrVolume,
            Market::UnitedKingdom => SoniaVolume,
        });
        if volume_history.len() == VOLUME_HISTORY {
            let reference = median(volume_history.iter().copied());
            let volume_change = 100.0 * (volume / reference - 1.0);
            let values = match market {
                Market::Us => vec![
                    100.0 * (get(Sofr) - get(Effr)),
                    100.0 * get(SofrTail),
                    100.0 * (get(Sofr) - get(Tgcr)),
                    100.0 * (get(Obfr) - get(Effr)),
                    volume_change,
                    100.0 * get(EffrTail),
                ],
                Market::EuroArea => vec![
                    100.0 * (get(Estr) - get(EcbDeposit)),
                    100.0 * (get(EstrP75) - get(EstrP25)),
                    volume_change,
                    get(EstrBanks),
                    get(EstrConcentration),
                ],
                Market::UnitedKingdom => vec![
                    100.0 * (get(Sonia) - get(BoeBankRate)),
                    100.0 * (get(SoniaP75) - get(SoniaP25)),
                    100.0 * (get(SoniaP90) - get(SoniaP75)),
                    100.0 * (get(SoniaP25) - get(SoniaP10)),
                    volume_change,
                ],
            };
            ready.push(SessionValues {
                day,
                values: values.into_iter().map(rounded).collect(),
            });
            volume_history.pop_front();
        } else {
            context_days += 1;
        }
        volume_history.push_back(volume);
    }
    MarketHistory {
        source_fields,
        withheld_fields,
        context_days,
        excluded,
        ready,
    }
}

fn fit_market(market: Market, input: &Input, recipe: &str) -> Result<MarketResult> {
    let MarketHistory {
        source_fields,
        withheld_fields,
        context_days,
        excluded,
        ready,
    } = prepare_market(market, &input.batches);
    let features = features(market);
    let (fits, sessions) = walk_forward(&features, &ready);
    let (patterns, isolation) = if recipe == DAILY_RECIPE {
        (None, None)
    } else {
        let (patterns, isolation) = patterns::review(
            &features,
            &ready,
            &excluded,
            &fits,
            matches!(recipe, RECIPE | REPO_REPORT_RECIPE),
        );
        (Some(patterns), isolation)
    };
    let repo_comparison = input
        .repo_balances
        .as_ref()
        .filter(|_| market == Market::Us)
        .map(|batches| {
            repo::compare(
                &input.selection,
                batches,
                &features,
                &ready,
                &excluded,
                &fits,
            )
        })
        .transpose()?;
    Ok(MarketResult {
        market,
        features,
        source_fields,
        withheld_fields,
        observations_before_first_score: context_days + ready.len().min(TRAIN + CALIBRATE),
        excluded,
        fits,
        sessions,
        patterns,
        isolation,
        repo_comparison,
    })
}

struct Model {
    scales: Vec<(f64, f64)>,
    training: Vec<Vec<f64>>,
    threshold: f64,
    rate_threshold: f64,
}

impl Model {
    fn fit(features: &[Feature], history: &[SessionValues]) -> Self {
        let (training, calibration) = history.split_at(TRAIN);
        let mut model = Self::from_training(features, training);
        model.threshold = alert_quantile(
            calibration
                .iter()
                .map(|session| model.score(&deviations(&model.scales, &session.values))),
        );
        model.rate_threshold = alert_quantile(
            calibration
                .iter()
                .map(|session| model.rate_distance(&session.values)),
        );
        model
    }

    fn from_training(features: &[Feature], training: &[SessionValues]) -> Self {
        let scales = features
            .iter()
            .enumerate()
            .map(|(index, feature)| {
                let center = median(training.iter().map(|session| session.values[index]));
                let mad = median(
                    training
                        .iter()
                        .map(|session| (session.values[index] - center).abs()),
                );
                (center, (1.4826 * mad).max(feature.minimum_scale))
            })
            .collect::<Vec<_>>();
        Self {
            training: training
                .iter()
                .map(|session| deviations(&scales, &session.values))
                .collect(),
            scales,
            threshold: 0.0,
            rate_threshold: 0.0,
        }
    }

    fn score(&self, point: &[f64]) -> f64 {
        nearest_score(&self.training, point)
    }

    fn rate_distance(&self, values: &[f64]) -> f64 {
        rounded((values[0] - self.scales[0].0).abs())
    }
}

fn nearest_score(training: &[Vec<f64>], point: &[f64]) -> f64 {
    let mut distances: Vec<_> = training
        .iter()
        .map(|neighbor| squared_distance(neighbor, point))
        .collect();
    let (closest, _, _) = distances.select_nth_unstable_by(NEIGHBORS, f64::total_cmp);
    closest.sort_unstable_by(f64::total_cmp);
    rounded((closest.iter().sum::<f64>() / (point.len() * NEIGHBORS) as f64).sqrt())
}

fn squared_distance(left: &[f64], right: &[f64]) -> f64 {
    left.iter().zip(right).map(|(a, b)| (a - b).powi(2)).sum()
}

fn deviations(scales: &[(f64, f64)], values: &[f64]) -> Vec<f64> {
    values
        .iter()
        .zip(scales)
        .map(|(&value, &(center, scale))| (value - center) / scale)
        .collect()
}

fn rounded(value: f64) -> f64 {
    if value.abs() < 0.00005 {
        0.0
    } else {
        (value * 10_000.0).round() / 10_000.0
    }
}

fn median(values: impl Iterator<Item = f64>) -> f64 {
    let mut values: Vec<_> = values.collect();
    values.sort_unstable_by(f64::total_cmp);
    (values[values.len() / 2] + values[(values.len() - 1) / 2]) / 2.0
}

fn alert_quantile(values: impl Iterator<Item = f64>) -> f64 {
    let mut values: Vec<_> = values.collect();
    values.sort_unstable_by(f64::total_cmp);
    values[(values.len() * ALERT_QUANTILE_PER_THOUSAND).div_ceil(1000) - 1]
}

fn quarter_end(day: NaiveDate) -> bool {
    if !day.month().is_multiple_of(3) {
        return false;
    }
    let last = if day.month() == 9 || day.month() == 6 {
        30
    } else {
        31
    };
    day.day() + 3 >= last
}

fn walk_forward(features: &[Feature], days: &[SessionValues]) -> (Vec<FitWindow>, Vec<Session>) {
    let mut fits = Vec::new();
    let mut sessions = Vec::new();
    let mut first = TRAIN + CALIBRATE;
    while first < days.len() {
        let first_day = days[first].day;
        let count = days[first..].partition_point(|session| {
            (session.day.year(), session.day.month()) <= (first_day.year(), first_day.month())
        });
        let history = &days[first - TRAIN - CALIBRATE..first];
        let model = Model::fit(features, history);
        fits.push(FitWindow {
            training_from: history[0].day,
            training_through: history[TRAIN - 1].day,
            calibration_from: history[TRAIN].day,
            calibration_through: history[TRAIN + CALIBRATE - 1].day,
            first_score: first_day,
            last_score: days[first + count - 1].day,
            threshold: model.threshold,
            rate_threshold: model.rate_threshold,
        });
        for session in &days[first..first + count] {
            let deviations = deviations(&model.scales, &session.values);
            let score = model.score(&deviations);
            sessions.push(Session {
                day: session.day,
                fit: fits.len() - 1,
                score,
                alert: score > model.threshold,
                spread_only_alert: model.rate_distance(&session.values) > model.rate_threshold,
                quarter_end: quarter_end(session.day),
                values: session.values.clone(),
                deviations: deviations.into_iter().map(rounded).collect(),
            });
        }
        first += count;
    }
    (fits, sessions)
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct EpisodeResult {
    pub id: String,
    pub name: String,
    pub source: Option<String>,
    pub from: NaiveDate,
    pub through: NaiveDate,
    pub market: Market,
    pub sessions: usize,
    pub alerts: usize,
    pub spread_only_alerts: usize,
    pub first_alert: Option<NaiveDate>,
}

fn episodes(markets: &[MarketResult]) -> Vec<EpisodeResult> {
    let windows = [
        (
            "repo_2019",
            "September 2019 US repo stress",
            Some(
                "https://www.federalreserve.gov/econres/notes/feds-notes/what-happened-in-money-markets-in-september-2019-20200227.html",
            ),
            date(2019, 9, 16),
            date(2019, 9, 18),
            Some(Market::Us),
        ),
        (
            "cash_2020",
            "March 2020 dash for cash",
            Some(
                "https://www.federalreserve.gov/publications/2020-november-financial-stability-report-borrowing.htm",
            ),
            date(2020, 3, 16),
            date(2020, 3, 20),
            None,
        ),
        (
            "banks_2023",
            "March 2023 banking stress",
            Some(
                "https://www.ecb.europa.eu/press/financial-stability-publications/fsr/html/ecb.fsr202305~65f8cb74d7.en.html",
            ),
            date(2023, 3, 13),
            date(2023, 3, 17),
            None,
        ),
        (
            "comparison",
            "Comparison period outside these episodes",
            None,
            date(2023, 7, 3),
            date(2023, 8, 31),
            None,
        ),
        (
            "sterling_cash_2020",
            "March 2020 sterling dash for cash",
            Some(
                "https://www.bankofengland.co.uk/financial-stability-paper/2021/the-role-of-non-bank-financial-intermediaries-in-the-dash-for-cash-in-sterling-markets",
            ),
            date(2020, 3, 16),
            date(2020, 3, 24),
            Some(Market::UnitedKingdom),
        ),
        (
            "gilt_2022",
            "September 2022 UK gilt market disruption",
            Some(
                "https://www.bankofengland.co.uk/news/2022/september/bank-of-england-announces-gilt-market-operation",
            ),
            date(2022, 9, 23),
            date(2022, 9, 30),
            Some(Market::UnitedKingdom),
        ),
    ];
    let mut episodes = Vec::new();
    for (id, name, source, from, through, scope) in windows {
        for market in markets
            .iter()
            .filter(|market| scope.is_none_or(|scope| scope == market.market))
        {
            let sessions: Vec<_> = market
                .sessions
                .iter()
                .filter(|session| (from..=through).contains(&session.day))
                .collect();
            episodes.push(EpisodeResult {
                id: id.into(),
                name: name.into(),
                source: source.map(str::to_owned),
                from,
                through,
                market: market.market,
                sessions: sessions.len(),
                alerts: sessions.iter().filter(|session| session.alert).count(),
                spread_only_alerts: sessions
                    .iter()
                    .filter(|session| session.spread_only_alert)
                    .count(),
                first_alert: sessions
                    .iter()
                    .find(|session| session.alert)
                    .map(|session| session.day),
            });
        }
    }
    episodes
}

#[cfg(test)]
mod tests;
