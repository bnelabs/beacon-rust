//! Historical comparison of funding forests with and without repo balances.

use std::collections::BTreeMap;

use chrono::{DateTime, NaiveDate, Utc};
use serde::{Deserialize, Serialize};

use super::isolation::Forest;
use super::patterns::{self, LENGTH};
use super::{
    Exclusion, Feature, FitWindow, Market, Model, Selection, SessionValues, alert_quantile, date,
    rounded,
};
use crate::monitoring::{Feed, ProviderBatch, PublicRequest, Window, public_request};
use crate::{Result, invalid, sha256};

pub const RECIPE: &str = "us-funding-repo-forest-1.0.0";
const FEEDS: [Feed; 2] = [Feed::OfrDvpOvernight, Feed::OfrDvpOver30];
const MAX_BYTES: usize = 1024 * 1024;

#[derive(Debug, Serialize)]
pub struct Request {
    pub feed: Feed,
    pub window: Window,
    pub source: PublicRequest,
    pub label: &'static str,
    pub max_bytes: usize,
}

pub fn plan(selection: &Selection) -> Result<[Request; 2]> {
    selection.validate()?;
    let window = Window {
        from: selection.from.max(date(2020, 9, 9)),
        through: selection.through,
    };
    if !selection.markets.contains(&Market::Us) || window.from > window.through {
        return Err(invalid(
            "Choose United States funding and dates from 9 September 2020 or later to include repo balances.",
        ));
    }
    Ok(FEEDS.map(|feed| Request {
        feed,
        window,
        source: public_request(feed, window).expect("OFR has a public request"),
        label: feed.contract().title,
        max_bytes: MAX_BYTES,
    }))
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Batch {
    feed: Feed,
    window: Window,
    retrieved_at: DateTime<Utc>,
    response_sha256: String,
    raw: String,
}

impl Batch {
    pub fn collect(
        feed: Feed,
        window: Window,
        raw: Vec<u8>,
        retrieved_at: DateTime<Utc>,
    ) -> Result<Self> {
        let response_sha256 = sha256(&raw);
        let raw = String::from_utf8(raw).map_err(|_| invalid("Unreadable OFR response."))?;
        let batch = Self {
            feed,
            window,
            retrieved_at,
            response_sha256,
            raw,
        };
        batch.parse()?;
        Ok(batch)
    }

    fn parse(&self) -> Result<ProviderBatch> {
        if !FEEDS.contains(&self.feed)
            || self.window.from < date(2020, 9, 9)
            || self.window.through >= self.retrieved_at.date_naive()
            || self.raw.len() > MAX_BYTES
            || sha256(self.raw.as_bytes()) != self.response_sha256
        {
            return Err(invalid(
                "The repo series, dates or response checksum differ from the saved data.",
            ));
        }
        ProviderBatch::parse(self.feed, self.window, self.raw.as_bytes(), None)
    }

    fn source(&self, parsed: &ProviderBatch) -> SourceEvidence {
        let rows = parsed.observations();
        SourceEvidence {
            feed: self.feed,
            series_key: self.feed.contract().series_key.into(),
            window: self.window,
            retrieved_at: self.retrieved_at,
            response_sha256: self.response_sha256.clone(),
            positions: rows.len(),
            first_period: rows.first().expect("verified nonempty source").period,
            last_period: rows.last().expect("verified nonempty source").period,
            unavailable: rows.iter().filter(|row| row.value.is_none()).count(),
            zero: rows.iter().filter(|row| row.value == Some(0.0)).count(),
        }
    }
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct SourceEvidence {
    pub feed: Feed,
    pub series_key: String,
    pub window: Window,
    pub retrieved_at: DateTime<Utc>,
    pub response_sha256: String,
    pub positions: usize,
    pub first_period: NaiveDate,
    pub last_period: NaiveDate,
    pub unavailable: usize,
    pub zero: usize,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Comparison {
    pub recipe: String,
    pub sources: [SourceEvidence; 2],
    pub features: Vec<Feature>,
    pub matched_sessions: usize,
    pub sessions_missing_balances: usize,
    pub fits: Vec<Fit>,
    pub scores: Vec<Score>,
    pub review_windows: Vec<Case>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Fit {
    pub training_from: NaiveDate,
    pub training_through: NaiveDate,
    pub training_windows: usize,
    pub calibration_from: NaiveDate,
    pub calibration_through: NaiveDate,
    pub calibration_windows: usize,
    pub rates_and_trades_alert_above: f64,
    pub with_repo_balances_alert_above: f64,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Score {
    pub days: [NaiveDate; LENGTH],
    pub fit: usize,
    pub rates_and_trades_score: f64,
    pub rates_and_trades_alert: bool,
    pub with_repo_balances_score: f64,
    pub with_repo_balances_alert: bool,
    pub repo_balance_changes: [f64; 2],
    pub signal_effects: Vec<f64>,
}

impl Score {
    pub fn day(&self) -> NaiveDate {
        self.days[LENGTH - 1]
    }
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Case {
    pub name: String,
    pub from: NaiveDate,
    pub through: NaiveDate,
    pub compared: usize,
    pub rates_and_trades_flags: usize,
    pub with_repo_balances_flags: usize,
    pub rates_and_trades_only: usize,
    pub with_repo_balances_only: usize,
    pub first_rates_and_trades_flag: Option<NaiveDate>,
    pub first_with_repo_balances_flag: Option<NaiveDate>,
}

impl Comparison {
    pub fn on(&self, day: NaiveDate) -> Option<&Score> {
        self.scores
            .binary_search_by_key(&day, Score::day)
            .ok()
            .map(|index| &self.scores[index])
    }

    fn count(&self, name: &str, from: NaiveDate, through: NaiveDate) -> Case {
        let mut result = Case {
            name: name.into(),
            from,
            through,
            compared: 0,
            rates_and_trades_flags: 0,
            with_repo_balances_flags: 0,
            rates_and_trades_only: 0,
            with_repo_balances_only: 0,
            first_rates_and_trades_flag: None,
            first_with_repo_balances_flag: None,
        };
        for score in self
            .scores
            .iter()
            .filter(|score| (from..=through).contains(&score.day()))
        {
            result.compared += 1;
            if score.rates_and_trades_alert {
                result.rates_and_trades_flags += 1;
                result
                    .first_rates_and_trades_flag
                    .get_or_insert(score.day());
            }
            if score.with_repo_balances_alert {
                result.with_repo_balances_flags += 1;
                result
                    .first_with_repo_balances_flag
                    .get_or_insert(score.day());
            }
            result.rates_and_trades_only +=
                usize::from(score.rates_and_trades_alert && !score.with_repo_balances_alert);
            result.with_repo_balances_only +=
                usize::from(score.with_repo_balances_alert && !score.rates_and_trades_alert);
        }
        result
    }
}

pub(super) fn validate_selection(selection: &Selection, batches: &[Batch; 2]) -> Result<()> {
    for (batch, request) in batches.iter().zip(plan(selection)?) {
        if batch.feed != request.feed || batch.window != request.window {
            return Err(invalid(
                "Collect both preliminary OFR repo series for the selected dates.",
            ));
        }
    }
    Ok(())
}

pub(super) fn compare(
    selection: &Selection,
    batches: &[Batch; 2],
    features: &[Feature],
    sessions: &[SessionValues],
    excluded: &[Exclusion],
    daily_fits: &[FitWindow],
) -> Result<Comparison> {
    let [overnight, term] = batches;
    let overnight_data = overnight.parse()?;
    let term_data = term.parse()?;
    let position = |data: &ProviderBatch| {
        data.observations()
            .iter()
            .filter_map(|row| {
                row.value
                    .filter(|value| *value > 0.0)
                    .map(|value| (row.period, value))
            })
            .collect::<BTreeMap<_, _>>()
    };
    let changes = daily_changes(
        sessions,
        excluded,
        &position(&overnight_data),
        &position(&term_data),
    );
    let mut comparison = Comparison {
        recipe: RECIPE.into(),
        sources: [overnight.source(&overnight_data), term.source(&term_data)],
        features: features.to_vec(),
        matched_sessions: changes.len(),
        sessions_missing_balances: sessions
            .iter()
            .filter(|session| {
                (overnight.window.from..=overnight.window.through).contains(&session.day)
            })
            .count()
            - changes.len(),
        fits: Vec::new(),
        scores: Vec::new(),
        review_windows: Vec::new(),
    };
    comparison.features.extend([
        Feature {
            label: "Change in overnight and open repo balances".into(),
            unit: "log percent".into(),
            minimum_scale: 1.0,
        },
        Feature {
            label: "Change in repo balances beyond 30 days".into(),
            unit: "log percent".into(),
            minimum_scale: 1.0,
        },
    ]);
    for fit in daily_fits {
        let mut paths = patterns::windows(sessions, excluded, fit, 1);
        for group in [
            &mut paths.training,
            &mut paths.calibration,
            &mut paths.later,
        ] {
            group.retain(|path| path.iter().all(|day| changes.contains_key(&day.day)));
        }
        if paths.can_fit() && !paths.later.is_empty() {
            comparison.score_window(features, paths, &changes);
        }
    }
    comparison.review_windows = [
        ("Full selected history", selection.from, selection.through),
        (
            "March 2023 US banking stress",
            date(2023, 3, 13),
            date(2023, 3, 17),
        ),
        ("April 2025 comparison", date(2025, 4, 2), date(2025, 4, 16)),
        (
            "Late 2025 repo pressure",
            date(2025, 9, 24),
            date(2025, 12, 31),
        ),
        (
            "January 2025 through October 2026",
            date(2025, 1, 1),
            date(2026, 10, 31),
        ),
    ]
    .into_iter()
    .map(|(name, from, through)| comparison.count(name, from, through))
    .collect();
    Ok(comparison)
}

fn daily_changes(
    sessions: &[SessionValues],
    excluded: &[Exclusion],
    overnight: &BTreeMap<NaiveDate, f64>,
    term: &BTreeMap<NaiveDate, f64>,
) -> BTreeMap<NaiveDate, [f64; 2]> {
    sessions
        .windows(2)
        .filter_map(|days| {
            let (previous, day) = (days[0].day, days[1].day);
            let skipped = excluded.get(excluded.partition_point(|row| row.day <= previous));
            if (day - previous).num_days() > 4 || skipped.is_some_and(|row| row.day < day) {
                return None;
            }
            let change = |values: &BTreeMap<NaiveDate, f64>| {
                Some(rounded(
                    100.0 * (values.get(&day)?.ln() - values.get(&previous)?.ln()),
                ))
            };
            Some((day, [change(overnight)?, change(term)?]))
        })
        .collect()
}

impl Comparison {
    fn score_window(
        &mut self,
        features: &[Feature],
        paths: patterns::Windows<'_>,
        changes: &BTreeMap<NaiveDate, [f64; 2]>,
    ) {
        let enrich_day = |day: &SessionValues| {
            let mut session = day.clone();
            session.values.extend(changes[&session.day]);
            session
        };
        let enrich = |path: &[SessionValues]| -> [SessionValues; LENGTH] {
            std::array::from_fn(|index| enrich_day(&path[index]))
        };
        let endpoints = paths
            .training
            .iter()
            .map(|path| path[LENGTH - 1].clone())
            .collect::<Vec<_>>();
        let enriched_endpoints = endpoints.iter().map(enrich_day).collect::<Vec<_>>();
        let base = Model::from_training(features, &endpoints);
        let enriched = Model::from_training(&self.features, &enriched_endpoints);
        let base_patterns = paths
            .training
            .iter()
            .map(|path| patterns::vector(&base, path))
            .collect::<Vec<_>>();
        let enriched_patterns = paths
            .training
            .iter()
            .map(|path| patterns::vector(&enriched, &enrich(path)))
            .collect::<Vec<_>>();
        let base_forest = Forest::fit(&base_patterns);
        let enriched_forest = Forest::fit(&enriched_patterns);
        let base_level = alert_quantile(
            paths
                .calibration
                .iter()
                .map(|path| base_forest.score(&patterns::vector(&base, path))),
        );
        let enriched_level = alert_quantile(
            paths
                .calibration
                .iter()
                .map(|path| enriched_forest.score(&patterns::vector(&enriched, &enrich(path)))),
        );
        let fit = self.fits.len();
        self.fits.push(Fit {
            training_from: paths.training.first().expect("training windows")[0].day,
            training_through: paths.training.last().expect("training windows")[LENGTH - 1].day,
            training_windows: paths.training.len(),
            calibration_from: paths.calibration.first().expect("calibration windows")[0].day,
            calibration_through: paths.calibration.last().expect("calibration windows")[LENGTH - 1]
                .day,
            calibration_windows: paths.calibration.len(),
            rates_and_trades_alert_above: base_level,
            with_repo_balances_alert_above: enriched_level,
        });
        for path in paths.later {
            let base_score = base_forest.score(&patterns::vector(&base, path));
            let point = patterns::vector(&enriched, &enrich(path));
            let enriched_score = enriched_forest.score(&point);
            self.scores.push(Score {
                days: std::array::from_fn(|index| path[index].day),
                fit,
                rates_and_trades_score: base_score,
                rates_and_trades_alert: base_score > base_level,
                with_repo_balances_score: enriched_score,
                with_repo_balances_alert: enriched_score > enriched_level,
                repo_balance_changes: changes[&path[LENGTH - 1].day],
                signal_effects: enriched_forest.signal_effects(
                    &point,
                    self.features.len(),
                    enriched_score,
                ),
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::liquidity::ExclusionReason;

    #[test]
    fn a_missing_balance_breaks_the_change_on_both_adjacent_pairs() {
        let days = [
            date(2023, 3, 10),
            date(2023, 3, 13),
            date(2023, 3, 14),
            date(2023, 3, 15),
        ];
        let sessions = days.map(|day| SessionValues {
            day,
            values: Vec::new(),
        });
        let overnight = BTreeMap::from([
            (days[0], 100.0),
            (days[1], 110.0),
            (days[2], 100.0),
            (days[3], 100.0),
        ]);
        let mut term = BTreeMap::from([(days[0], 200.0), (days[1], 170.0), (days[3], 160.0)]);
        let available = daily_changes(&sessions, &[], &overnight, &term);
        assert_eq!(available, BTreeMap::from([(days[1], [9.5310, -16.2519])]));
        term.insert(days[2], 170.0);
        let missing = Exclusion {
            day: days[2],
            reason: ExclusionReason::Missing,
            missing: Vec::new(),
        };
        let remaining = [
            sessions[0].clone(),
            sessions[1].clone(),
            sessions[3].clone(),
        ];
        assert_eq!(
            daily_changes(&remaining, &[missing], &overnight, &term),
            available
        );
    }
}
