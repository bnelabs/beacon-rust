use anyhow::{Context, Result, ensure};
use beacon_core::liquidity::{Market, Report, Selection};
use chrono::NaiveDate;
use rmcp::schemars::{self, JsonSchema};
use serde::Deserialize;
use serde_json::{Value, json};

use super::Tools;
use crate::liquidity;

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
enum FundingMarket {
    Us,
    EuroArea,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct FitLiquidity {
    /// First historical date in YYYY-MM-DD. Use 2018-04-03 for all US history.
    from: String,
    /// Last date in YYYY-MM-DD, inclusive, through yesterday.
    through: String,
    /// One or both funding markets.
    markets: Vec<FundingMarket>,
    /// An optional trading date to inspect after fitting, in YYYY-MM-DD.
    day: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct InspectLiquidity {
    /// An optional trading date to inspect, in YYYY-MM-DD.
    day: Option<String>,
}

impl Tools {
    pub(crate) fn fit_liquidity(&self, args: FitLiquidity) -> Result<Value> {
        ensure!(
            self.allow_public_funding,
            "This connection needs the public funding permission (--allow-public-funding)."
        );
        let day = args.day.as_deref().map(date).transpose()?;
        let selection = Selection {
            from: date(&args.from)?,
            through: date(&args.through)?,
            markets: args
                .markets
                .into_iter()
                .map(|market| match market {
                    FundingMarket::Us => Market::Us,
                    FundingMarket::EuroArea => Market::EuroArea,
                })
                .collect(),
        };
        let report = liquidity::fit(selection, |_, _, _| {})?;
        Ok(summary(&report, day))
    }

    pub(crate) fn replay_liquidity(&self, args: InspectLiquidity) -> Result<Value> {
        let selected = self.funding_report.as_deref().context(
            "Choose a saved liquidity report when starting this connection (--funding-report).",
        )?;
        let day = args.day.as_deref().map(date).transpose()?;
        Ok(summary(&liquidity::replay(selected)?, day))
    }
}

fn date(text: &str) -> Result<NaiveDate> {
    text.parse().context("Use a date in YYYY-MM-DD format.")
}

fn summary(report: &Report, day: Option<NaiveDate>) -> Value {
    json!({
        "recipe": report.recipe,
        "input_sha256": report.input_sha256,
        "selection": report.input.selection,
        "markets": report.markets.iter().map(|market| {
            let session = day.and_then(|day| market.sessions.iter().find(|session| session.day == day));
            let exclusion = day.and_then(|day| market.excluded.iter().find(|exclusion| exclusion.day == day));
            json!({
                "market": market.market,
                "source_fields": market.source_fields,
                "excluded_dates": market.excluded.len(),
                "sessions_scored": market.sessions.len(),
                "first_score": market.sessions.first().map(|session| session.day),
                "last_score": market.sessions.last().map(|session| session.day),
                "alerts": market.sessions.iter().filter(|session| session.alert).count(),
                "features": market.features,
                "selected_day": day,
                "session": session,
                "fit": session.map(|session| &market.fits[session.fit]),
                "exclusion": exclusion,
            })
        }).collect::<Vec<_>>(),
        "episodes": report.episodes,
    })
}
