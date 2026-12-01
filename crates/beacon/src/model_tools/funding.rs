use anyhow::{Context, Result, ensure};
use beacon_core::liquidity::{Market, Report, Selection, explain, shock, weekly};
use beacon_core::{parse_cutoff, primary_credit::Clock};
use chrono::NaiveDate;
use rmcp::schemars::{self, JsonSchema};
use serde::Deserialize;
use serde_json::{Value, json};

use super::Tools;
use crate::{fed_borrowing, liquidity};

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
enum FundingMarket {
    Us,
    EuroArea,
    UnitedKingdom,
}

impl From<FundingMarket> for Market {
    fn from(market: FundingMarket) -> Self {
        match market {
            FundingMarket::Us => Self::Us,
            FundingMarket::EuroArea => Self::EuroArea,
            FundingMarket::UnitedKingdom => Self::UnitedKingdom,
        }
    }
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct FitLiquidity {
    /// First historical date in YYYY-MM-DD. Use 2018-04-03 for all US history.
    from: String,
    /// Last date in YYYY-MM-DD, inclusive, through yesterday.
    through: String,
    /// Choose the United States, euro area or United Kingdom funding markets.
    markets: Vec<FundingMarket>,
    /// Compare the US funding forest with and without official repo balances.
    include_us_repo_balances: Option<bool>,
    /// Allow a result for complete markets if another source is unavailable.
    use_available_markets: Option<bool>,
    /// An optional trading date to inspect after fitting, in YYYY-MM-DD.
    day: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct InspectLiquidity {
    /// An optional trading date to inspect, in YYYY-MM-DD.
    day: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct TestFundingShock {
    market: FundingMarket,
    /// An isolation forest score date in YYYY-MM-DD.
    day: String,
    /// Increase in borrowing premium, from 0 to 1000 basis points.
    widening_bps: f64,
    /// Reduction in the observed trading volume, from 0 to 100 percent.
    volume_drop_percent: f64,
    /// Apply the changes to all three sessions. The default changes the final session only.
    all_three: Option<bool>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct InspectFedBorrowing {
    /// As-of date or exact UTC timestamp.
    cutoff: String,
    /// Use the original archive receipt times instead of publication times.
    local_receipt: Option<bool>,
    /// Use the archive selected at launch instead of the built-in March 2023 data.
    use_selected_archive: Option<bool>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct CompareWeeklyLiquidity {
    /// Optional Wednesday to inspect in YYYY-MM-DD.
    week: Option<String>,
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
            markets: args.markets.into_iter().map(Market::from).collect(),
        };
        let (report, issues) = liquidity::fit(
            selection,
            args.include_us_repo_balances.unwrap_or(false),
            args.use_available_markets.unwrap_or(false),
            |_, _, _| {},
        )?;
        let mut result = summary(&report, day)?;
        if !issues.is_empty() {
            result["source_issues"] = serde_json::to_value(issues)?;
        }
        Ok(result)
    }

    pub(crate) fn replay_liquidity(&self, args: InspectLiquidity) -> Result<Value> {
        let selected = self.funding_report.as_deref().context(
            "Choose a saved liquidity report when starting this connection (--funding-report).",
        )?;
        let day = args.day.as_deref().map(date).transpose()?;
        summary(&liquidity::replay(selected)?, day)
    }

    pub(crate) fn test_funding_shock(&self, args: TestFundingShock) -> Result<Value> {
        let file = self.funding_report.as_deref().context(
            "Choose a saved liquidity report when starting this connection (--funding-report).",
        )?;
        Ok(serde_json::to_value(liquidity::shock(
            file,
            shock::Settings {
                market: args.market.into(),
                day: date(&args.day)?,
                widening_bps: args.widening_bps,
                volume_drop_percent: args.volume_drop_percent,
                duration: if args.all_three.unwrap_or(false) {
                    shock::Duration::AllThree
                } else {
                    shock::Duration::LastSession
                },
            },
        )?)?)
    }

    pub(crate) fn inspect_fed_borrowing(&self, args: InspectFedBorrowing) -> Result<Value> {
        let archive = if args.use_selected_archive.unwrap_or(false) {
            let selected = self.fed_borrowing_archive.as_deref().context(
                "Choose an archive when starting the connection (--fed-borrowing-archive).",
            )?;
            fed_borrowing::open(selected)?
        } else {
            fed_borrowing::sample(Default::default())?
        };
        let clock = if args.local_receipt.unwrap_or(false) {
            Clock::Local
        } else {
            Clock::Public
        };
        let view = archive.as_of(parse_cutoff(&args.cutoff)?, clock)?;
        Ok(json!({
            "series": view.series,
            "input_sha256": view.input_sha256,
            "cutoff": view.cutoff,
            "clock": view.clock,
            "latest": view.releases.first(),
            "visible_releases": view.releases.len(),
            "weekly_change_usd_millions": view.weekly_change_usd_millions
        }))
    }

    pub(crate) fn compare_weekly_liquidity(&self, args: CompareWeeklyLiquidity) -> Result<Value> {
        let funding_file = self
            .funding_report
            .as_deref()
            .context("Choose a saved liquidity report (--funding-report).")?;
        let borrowing_file = self
            .fed_borrowing_archive
            .as_deref()
            .context("Choose a dated Fed borrowing archive (--fed-borrowing-archive).")?;
        let week = args.week.as_deref().map(date).transpose()?;
        let funding = liquidity::replay(funding_file)?.input;
        let borrowing = fed_borrowing::open(borrowing_file)?;
        let report = weekly::Report::run(weekly::Input { funding, borrowing })?;
        Ok(json!({
            "recipe": report.recipe,
            "input_sha256": report.input_sha256,
            "scored_weeks": report.weeks.len(),
            "unavailable_weeks": report.unavailable.len(),
            "periods": report.periods,
            "episodes": report.episodes,
            "selected_week": week.and_then(|day| report.weeks.iter().find(|week| week.wednesday == day)),
            "selected_unavailable_week": week.and_then(|day| report.unavailable.iter().find(|week| week.wednesday == day)),
        }))
    }
}

fn date(text: &str) -> Result<NaiveDate> {
    text.parse().context("Use a date in YYYY-MM-DD format.")
}

fn summary(report: &Report, day: Option<NaiveDate>) -> Result<Value> {
    let markets = report
        .markets
        .iter()
        .map(|market| -> Result<Value> {
            let session =
                day.and_then(|day| market.sessions.iter().find(|session| session.day == day));
            let exclusion = day.and_then(|day| {
                market
                    .excluded
                    .iter()
                    .find(|exclusion| exclusion.day == day)
            });
            let explanation = session
                .map(|session| explain(&report.input, market.market, session.day))
                .transpose()?;
            let patterns = market.patterns.as_ref().map(|review| {
                let score = day.and_then(|day| review.on(day));
                json!({
                    "counts": review.count(report.input.selection.from..=report.input.selection.through),
                    "selected_pattern": score,
                    "fit": score.map(|score| &review.fits[score.fit]),
                })
            });
            let isolation = market.isolation.as_ref().map(|review| {
                let score = day.and_then(|day| review.on(day));
                json!({
                    "recipe": review.recipe,
                    "trees": review.trees,
                    "patterns_per_tree": review.patterns_per_tree,
                    "counts": market.isolation_counts(report.input.selection.from..=report.input.selection.through),
                    "selected_score": score,
                    "alert_above": score.map(|score| review.alert_levels[score.fit]),
                    "fit": score.and_then(|score| market.patterns.as_ref().map(|patterns| &patterns.fits[score.fit])),
                })
            });
            let repo_comparison = market.repo_comparison.as_ref().map(|review| {
                let score = day.and_then(|day| review.on(day));
                json!({
                    "recipe": review.recipe,
                    "sources": review.sources,
                    "features": review.features,
                    "training_fits": review.fits.len(),
                    "matched_sessions": review.matched_sessions,
                    "sessions_missing_balances": review.sessions_missing_balances,
                    "review_windows": review.review_windows,
                    "selected_score": score,
                    "fit": score.map(|score| &review.fits[score.fit]),
                })
            });
            Ok(json!({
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
                "explanation": explanation,
                "three_session_patterns": patterns,
                "isolation_forest": isolation,
                "repo_comparison": repo_comparison,
            }))
        })
        .collect::<Result<Vec<_>>>()?;
    let mut result = json!({
        "recipe": report.recipe,
        "input_sha256": report.input_sha256,
        "selection": report.input.selection,
        "markets": markets,
        "episodes": report.episodes,
    });
    if let Some(requested) = &report.input.requested_coverage {
        result["requested_coverage"] = serde_json::to_value(requested)?;
    }
    Ok(result)
}
