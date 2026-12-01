//! Re-score an observed funding pattern after changing two model inputs.

use super::{Input, Market, features, isolation, patterns, prepare_market, rounded, walk_forward};
use crate::{Result, digest, invalid};
use chrono::NaiveDate;
use serde::{Deserialize, Serialize};

pub const RECIPE: &str = "funding-shock-sensitivity-1.0.0";
const LENGTH: usize = patterns::LENGTH;

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Duration {
    #[default]
    LastSession,
    AllThree,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Settings {
    pub market: Market,
    pub day: NaiveDate,
    pub widening_bps: f64,
    pub volume_drop_percent: f64,
    #[serde(default)]
    pub duration: Duration,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Report {
    pub recipe: String,
    pub model_recipe: String,
    pub input_sha256: String,
    pub settings: Settings,
    pub days: [NaiveDate; LENGTH],
    pub training_through: NaiveDate,
    pub calibration_through: NaiveDate,
    pub alert_above: f64,
    pub observed: Reading,
    pub rates_only: Reading,
    pub volume_only: Reading,
    pub combined: Reading,
    pub changes: Vec<Change>,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
pub struct Reading {
    pub score: f64,
    pub alert: bool,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct Change {
    pub day: NaiveDate,
    pub premium_before_bps: f64,
    pub premium_after_bps: f64,
    pub volume_before_vs_median_percent: f64,
    pub volume_after_vs_median_percent: f64,
}

pub fn evaluate(input: &Input, settings: Settings) -> Result<Report> {
    if !(0.0..=1_000.0).contains(&settings.widening_bps)
        || !(0.0..=100.0).contains(&settings.volume_drop_percent)
    {
        return Err(invalid(
            "Enter a premium increase from 0 to 1,000 basis points and a volume reduction from 0 to 100 percent.",
        ));
    }
    input.validate()?;
    if !input.selection.markets.contains(&settings.market) {
        return Err(invalid("The funding report does not cover this market."));
    }
    let history = prepare_market(settings.market, &input.batches);
    let features = features(settings.market);
    let (fits, _) = walk_forward(&features, &history.ready);
    let no_score = || invalid("Choose a date with a three-session isolation forest score.");
    let fit = fits
        .iter()
        .find(|fit| (fit.first_score..=fit.last_score).contains(&settings.day))
        .ok_or_else(no_score)?;
    let windows = patterns::windows(&history.ready, &history.excluded, fit, 0);
    if !windows.can_fit() {
        return Err(no_score());
    }
    let path = windows
        .later
        .iter()
        .copied()
        .find(|path| path[LENGTH - 1].day == settings.day)
        .ok_or_else(no_score)?;
    let (model, patterns) = patterns::training_patterns(&features, &windows.training);
    let (forest, alert_above) = patterns::fit_forest(&model, &patterns, &windows.calibration);
    let read = |path| {
        let score = forest.score(&patterns::vector(&model, path));
        Reading {
            score,
            alert: score > alert_above,
        }
    };
    let volume_index = match settings.market {
        Market::Us | Market::UnitedKingdom => 4,
        Market::EuroArea => 2,
    };
    let start = match settings.duration {
        Duration::LastSession => LENGTH - 1,
        Duration::AllThree => 0,
    };
    let mut rates = path.to_vec();
    let mut volume = path.to_vec();
    let mut combined = path.to_vec();
    let mut changes = Vec::with_capacity(LENGTH - start);
    for index in start..LENGTH {
        let values = &path[index].values;
        let premium_before_bps = values[0];
        let premium_after_bps = rounded(premium_before_bps + settings.widening_bps);
        let volume_before_vs_median_percent = values[volume_index];
        let volume_after_vs_median_percent = if settings.volume_drop_percent == 0.0 {
            volume_before_vs_median_percent
        } else {
            // Convert the gap back to a ratio, apply the reduction, then restore the gap.
            rounded(
                (100.0 + volume_before_vs_median_percent)
                    * (1.0 - settings.volume_drop_percent / 100.0)
                    - 100.0,
            )
        };
        rates[index].values[0] = premium_after_bps;
        volume[index].values[volume_index] = volume_after_vs_median_percent;
        combined[index].values[0] = premium_after_bps;
        combined[index].values[volume_index] = volume_after_vs_median_percent;
        changes.push(Change {
            day: path[index].day,
            premium_before_bps,
            premium_after_bps,
            volume_before_vs_median_percent,
            volume_after_vs_median_percent,
        });
    }
    Ok(Report {
        recipe: RECIPE.into(),
        model_recipe: isolation::RECIPE.into(),
        input_sha256: digest(input)?,
        settings,
        days: std::array::from_fn(|index| path[index].day),
        training_through: windows.training[windows.training.len() - 1][LENGTH - 1].day,
        calibration_through: windows.calibration[windows.calibration.len() - 1][LENGTH - 1].day,
        alert_above,
        observed: read(path),
        rates_only: read(&rates),
        volume_only: read(&volume),
        combined: read(&combined),
        changes,
    })
}
