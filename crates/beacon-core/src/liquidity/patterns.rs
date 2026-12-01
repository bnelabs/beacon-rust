use super::isolation::{self, Forest};
use super::{Exclusion, Feature, FitWindow, Model, SessionValues, alert_quantile, deviations};
use chrono::NaiveDate;
use serde::{Deserialize, Serialize};
use std::ops::RangeInclusive;

pub(super) const LENGTH: usize = 3;
const MIN_TRAINING: usize = 200;
const MIN_CALIBRATION: usize = 45;

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct PatternReview {
    pub fits: Vec<PatternFit>,
    pub scores: Vec<PatternScore>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct PatternFit {
    pub training_from: NaiveDate,
    pub training_through: NaiveDate,
    pub training_patterns: usize,
    pub calibration_from: NaiveDate,
    pub calibration_through: NaiveDate,
    pub calibration_patterns: usize,
    pub alert_above: f64,
    pub single_day_alert_above: f64,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct PatternScore {
    pub days: [NaiveDate; LENGTH],
    pub fit: usize,
    pub score: f64,
    pub alert: bool,
    pub single_day_score: f64,
    pub single_day_alert: bool,
}

#[derive(Default, Serialize)]
pub struct PatternCounts {
    pub scored: usize,
    pub pattern_alerts: usize,
    pub single_day_alerts: usize,
    pub first_pattern_alert: Option<NaiveDate>,
    pub first_single_day_alert: Option<NaiveDate>,
}

pub(super) struct Windows<'a> {
    pub training: Vec<&'a [SessionValues]>,
    pub calibration: Vec<&'a [SessionValues]>,
    pub later: Vec<&'a [SessionValues]>,
}

impl Windows<'_> {
    pub fn can_fit(&self) -> bool {
        self.training.len() >= MIN_TRAINING && self.calibration.len() >= MIN_CALIBRATION
    }
}

pub(super) fn windows<'a>(
    sessions: &'a [SessionValues],
    excluded: &[Exclusion],
    daily: &FitWindow,
    prior_sessions: usize,
) -> Windows<'a> {
    let training = sessions.partition_point(|session| session.day < daily.training_from);
    let calibration = sessions.partition_point(|session| session.day < daily.calibration_from);
    let later = sessions.partition_point(|session| session.day < daily.first_score);
    let end = sessions.partition_point(|session| session.day <= daily.last_score);
    // Keep the two sessions used for scoring out of the alert-setting block.
    let boundary = later - (LENGTH - 1);
    Windows {
        training: complete_patterns(&sessions[training..calibration - prior_sessions], excluded),
        calibration: complete_patterns(&sessions[calibration..boundary - prior_sessions], excluded),
        later: complete_patterns(&sessions[boundary..end], excluded),
    }
}

impl PatternScore {
    pub fn day(&self) -> NaiveDate {
        self.days[LENGTH - 1]
    }
}

impl PatternReview {
    pub fn on(&self, day: NaiveDate) -> Option<&PatternScore> {
        self.scores
            .binary_search_by_key(&day, PatternScore::day)
            .ok()
            .map(|index| &self.scores[index])
    }

    pub fn count(&self, dates: RangeInclusive<NaiveDate>) -> PatternCounts {
        let mut counts = PatternCounts::default();
        for score in self
            .scores
            .iter()
            .filter(|score| dates.contains(&score.day()))
        {
            counts.scored += 1;
            if score.alert {
                counts.pattern_alerts += 1;
                counts.first_pattern_alert.get_or_insert(score.day());
            }
            if score.single_day_alert {
                counts.single_day_alerts += 1;
                counts.first_single_day_alert.get_or_insert(score.day());
            }
        }
        counts
    }
}

pub(super) fn review(
    features: &[Feature],
    sessions: &[SessionValues],
    excluded: &[Exclusion],
    daily_fits: &[FitWindow],
    include_forest: bool,
) -> (PatternReview, Option<isolation::Review>) {
    let mut result = PatternReview {
        fits: Vec::new(),
        scores: Vec::new(),
    };
    let mut isolation = include_forest.then(isolation::Review::default);
    for daily in daily_fits {
        let windows = windows(sessions, excluded, daily, 0);
        if !windows.can_fit() {
            continue;
        }
        let Windows {
            training,
            calibration,
            later,
        } = windows;

        let (model, patterns) = training_patterns(features, &training);
        let score_pattern = |path| super::nearest_score(&patterns, &vector(&model, path));
        let score_day = |path: &[SessionValues]| {
            model.score(&deviations(&model.scales, &path[LENGTH - 1].values))
        };
        let alert_above = alert_quantile(calibration.iter().copied().map(score_pattern));
        let single_day_alert_above = alert_quantile(calibration.iter().copied().map(score_day));
        let mut forest = isolation.as_mut().map(|review| {
            let (forest, level) = fit_forest(&model, &patterns, &calibration);
            review.alert_levels.push(level);
            (review, forest, level)
        });

        let fit = result.fits.len();
        result.fits.push(PatternFit {
            training_from: training[0][0].day,
            training_through: training[training.len() - 1][LENGTH - 1].day,
            training_patterns: training.len(),
            calibration_from: calibration[0][0].day,
            calibration_through: calibration[calibration.len() - 1][LENGTH - 1].day,
            calibration_patterns: calibration.len(),
            alert_above,
            single_day_alert_above,
        });
        for path in later {
            let point = vector(&model, path);
            let score = super::nearest_score(&patterns, &point);
            let single_day_score = score_day(path);
            result.scores.push(PatternScore {
                days: std::array::from_fn(|index| path[index].day),
                fit,
                score,
                alert: score > alert_above,
                single_day_score,
                single_day_alert: single_day_score > single_day_alert_above,
            });
            if let Some((review, forest, level)) = &mut forest {
                let score = forest.score(&point);
                review.scores.push(isolation::Score {
                    day: path[LENGTH - 1].day,
                    fit,
                    score,
                    alert: score > *level,
                    signal_effects: forest.signal_effects(&point, features.len(), score),
                });
            }
        }
    }
    (result, isolation)
}

pub(super) fn training_patterns(
    features: &[Feature],
    training: &[&[SessionValues]],
) -> (Model, Vec<Vec<f64>>) {
    let endpoints: Vec<_> = training
        .iter()
        .map(|path| path[LENGTH - 1].clone())
        .collect();
    let model = Model::from_training(features, &endpoints);
    let patterns = training.iter().map(|path| vector(&model, path)).collect();
    (model, patterns)
}

pub(super) fn fit_forest(
    model: &Model,
    patterns: &[Vec<f64>],
    calibration: &[&[SessionValues]],
) -> (Forest, f64) {
    let forest = Forest::fit(patterns);
    let level = alert_quantile(
        calibration
            .iter()
            .map(|path| forest.score(&vector(model, path))),
    );
    (forest, level)
}

fn complete_patterns<'a>(
    sessions: &'a [SessionValues],
    excluded: &[Exclusion],
) -> Vec<&'a [SessionValues]> {
    sessions
        .windows(LENGTH)
        .filter(|path| {
            let first = path[0].day;
            let last = path[LENGTH - 1].day;
            let next_exclusion =
                excluded.get(excluded.partition_point(|exclusion| exclusion.day < first));
            next_exclusion.is_none_or(|exclusion| exclusion.day > last)
                && path
                    .windows(2)
                    .all(|pair| (pair[1].day - pair[0].day).num_days() <= 4)
        })
        .collect()
}

pub(super) fn vector(model: &Model, path: &[SessionValues]) -> Vec<f64> {
    path.iter()
        .flat_map(|day| deviations(&model.scales, &day.values))
        .collect()
}
