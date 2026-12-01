use std::path::{Path, PathBuf};

use anyhow::{Context, Result, ensure};
use beacon_core::bea::Clock;
use beacon_core::monitoring::{Feed, View};
use beacon_core::parse_cutoff;
use chrono::Utc;
use rmcp::schemars::{self, JsonSchema};
use serde::Deserialize;
use serde_json::{Value, json};

use super::Tools;
use crate::monitoring;
use crate::store::Store;

#[derive(Clone)]
pub(crate) struct MonitoringScope {
    pub workspace: PathBuf,
    pub allow_changes: bool,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct InspectFeed {
    /// Exact ID from monitor_list.
    pub feed: String,
    /// Exact UTC cutoff. Defaults to the current time.
    pub known_by: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct RefreshFeed {
    /// Exact ID from monitor_list.
    pub feed: String,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct InspectSource {
    /// Exact ID from monitor_list_sources.
    pub source: String,
    /// Exact UTC cutoff. Defaults to now.
    pub known_by: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct RefreshSource {
    /// Exact ID from monitor_list_sources.
    pub source: String,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct SavedMonthlyForecast {
    /// Target ID from monitor_list_sources.
    pub target: String,
    /// One to seven different companion source IDs.
    pub signals: Vec<String>,
    /// First fitting, first range, last range, first evaluation and last evaluation month (YYYY-MM).
    pub months: [String; 5],
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct InspectGdpHistory {
    /// Quarter to inspect, for example 2024Q1.
    pub quarter: String,
    /// Date or exact UTC cutoff. Defaults to the current time.
    pub known_by: Option<String>,
    /// Use when the workspace first received each estimate.
    pub local_receipt: Option<bool>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct InspectBankFailures {
    /// Read the last edition received by this UTC date or timestamp. Defaults to now.
    pub known_by: Option<String>,
    /// Two-letter headquarters state or territory, for example CA.
    pub state: Option<String>,
    /// Earliest effective closure date, in YYYY-MM-DD format.
    pub from: Option<String>,
    /// Latest effective closure date, in YYYY-MM-DD format.
    pub through: Option<String>,
    /// Skip this many matching closures to continue a list.
    pub offset: Option<usize>,
    /// Return up to 50 closures. Defaults to 20.
    pub limit: Option<usize>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct ScheduleFeed {
    /// Exact ID from monitor_list.
    pub feed: String,
    /// Interval in hours, between 1 and 168.
    pub every_hours: Option<u16>,
    /// Turn off automatic refresh for this series.
    #[serde(default)]
    pub off: bool,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct ThresholdFeed {
    /// Exact ID from monitor_list.
    pub feed: String,
    /// Trigger when the value reaches or exceeds this number in the feed's units.
    pub above: Option<f64>,
    /// Trigger when the value reaches or falls below this number in the feed's units.
    pub below: Option<f64>,
    /// Remove the threshold.
    #[serde(default)]
    pub clear: bool,
}

pub(crate) fn list_monitoring() -> Value {
    json!({ "feeds": Feed::ALL.map(Feed::contract) })
}

impl Tools {
    pub(crate) fn fit_saved_monthly_forecast(&self, ask: SavedMonthlyForecast) -> Result<Value> {
        let workspace = self.monitoring_workspace(false)?;
        let plan = beacon_core::outlook::monthly::Plan::from_months(
            ask.months.each_ref().map(String::as_str),
        )?;
        Ok(crate::monthly_workbench::saved(workspace, plan, ask.target, &ask.signals)?.summary())
    }

    pub(crate) fn list_custom_sources(&self) -> Result<Value> {
        let workspace = self.monitoring_workspace(false)?;
        let sources = Store::readonly_custom_sources(workspace)?;
        Ok(json!({ "sources": sources.iter().map(|history| {
            let source = history.source();
            json!({ "id": source.id, "name": source.title, "series_key": source.series_key, "unit": source.unit })
        }).collect::<Vec<_>>() }))
    }

    pub(crate) fn inspect_custom_source(&self, ask: InspectSource) -> Result<Value> {
        let workspace = self.monitoring_workspace(false)?;
        let cutoff = ask
            .known_by
            .as_deref()
            .map(parse_cutoff)
            .transpose()?
            .unwrap_or_else(Utc::now);
        Ok(source_receipt(&crate::custom_sources::show(
            workspace,
            &ask.source,
            cutoff,
        )?))
    }

    pub(crate) fn refresh_custom_source(&self, ask: RefreshSource) -> Result<Value> {
        let workspace = self.monitoring_workspace(true)?;
        let (view, inserted) = crate::custom_sources::refresh(workspace, &ask.source, None)?;
        Ok(json!({ "inserted": inserted, "receipt": source_receipt(&view) }))
    }

    pub(crate) fn inspect_gdp_history(&self, args: InspectGdpHistory) -> Result<Value> {
        let path = self.monitoring_workspace(false)?;
        let cutoff = args
            .known_by
            .as_deref()
            .map(parse_cutoff)
            .transpose()?
            .unwrap_or_else(Utc::now);
        let clock = if args.local_receipt.unwrap_or(false) {
            Clock::Local
        } else {
            Clock::Public
        };
        let archive = Store::readonly_bea(path)?;
        Ok(serde_json::to_value(archive.as_of(
            cutoff,
            clock,
            Some(&args.quarter),
        )?)?)
    }

    pub(crate) fn refresh_gdp_history(&self) -> Result<Value> {
        let path = self.monitoring_workspace(true)?;
        Ok(crate::bea_data::summary(&crate::bea_data::refresh(path)?))
    }

    pub(crate) fn inspect_bank_failures(&self, args: InspectBankFailures) -> Result<Value> {
        let path = self.monitoring_workspace(false)?;
        let cutoff = args
            .known_by
            .as_deref()
            .map(parse_cutoff)
            .transpose()?
            .unwrap_or_else(Utc::now);
        let from = args
            .from
            .as_deref()
            .map(str::parse)
            .transpose()
            .context("Enter the first closure date as YYYY-MM-DD.")?;
        let through = args
            .through
            .as_deref()
            .map(str::parse)
            .transpose()
            .context("Enter the last closure date as YYYY-MM-DD.")?;
        let state = args.state.map(|code| code.trim().to_ascii_uppercase());
        let offset = args.offset.unwrap_or(0);
        let limit = args.limit.unwrap_or(20);
        ensure!((1..=50).contains(&limit), "Choose a limit from 1 to 50.");
        let mut view = crate::failure_data::status(path, cutoff)?;
        view.select(state.as_deref(), from, through)?;
        let count = view.events.len();
        let matches = view.events.get(offset..).unwrap_or_default();
        Ok(
            json!({"receipt": view.receipt, "known_by": cutoff, "total": count,
                "next_offset": (matches.len() > limit).then(|| offset + limit),
                "events": &matches[..matches.len().min(limit)],
            }),
        )
    }

    pub(crate) fn refresh_bank_failures(&self) -> Result<Value> {
        let path = self.monitoring_workspace(true)?;
        let (view, changed) = crate::failure_data::refresh(path)?;
        Ok(json!({"changed": changed, "receipt": view.receipt}))
    }

    pub(crate) fn inspect_monitoring(&self, args: InspectFeed) -> Result<Value> {
        let workspace = self.monitoring_workspace(false)?;
        let feed = args.feed.parse()?;
        let cutoff = args
            .known_by
            .as_deref()
            .map(parse_cutoff)
            .transpose()?
            .unwrap_or_else(Utc::now);
        let history = Store::readonly_monitor_history(workspace, feed)
            .context("Read the selected monitoring workspace.")?;
        Ok(receipt(&history.as_of(cutoff)?))
    }

    pub(crate) fn refresh_monitoring(&self, args: RefreshFeed) -> Result<Value> {
        let workspace = self.monitoring_workspace(true)?;
        let feed = args.feed.parse()?;
        let views = monitoring::refresh(workspace, &[feed])
            .context("Refresh the selected monitoring feed.")?;
        Ok(receipt(&views[0]))
    }

    pub(crate) fn schedule_monitoring(&self, args: ScheduleFeed) -> Result<Value> {
        let workspace = self.monitoring_workspace(true)?;
        let feed = args.feed.parse()?;
        let interval = monitoring::schedule_interval(args.every_hours, args.off)?;
        monitoring::set_schedule(workspace, feed, interval)
            .context("Set the selected monitoring schedule.")?;
        self.inspect_monitoring(InspectFeed {
            feed: args.feed,
            known_by: None,
        })
    }

    pub(crate) fn threshold_monitoring(&self, args: ThresholdFeed) -> Result<Value> {
        let workspace = self.monitoring_workspace(true)?;
        let feed = args.feed.parse()?;
        let rule = monitoring::threshold_rule(args.above, args.below, args.clear)?;
        monitoring::set_threshold(workspace, feed, rule)
            .context("Set the selected monitoring threshold.")?;
        self.inspect_monitoring(InspectFeed {
            feed: args.feed,
            known_by: None,
        })
    }

    fn monitoring_workspace(&self, write: bool) -> Result<&Path> {
        let scope = self
            .monitoring
            .as_ref()
            .context("Monitoring is outside the scope chosen for this connection.")?;
        if write {
            ensure!(
                scope.allow_changes,
                "This connection can read monitoring. Enable monitoring changes when starting it to refresh or change a rule."
            );
            Store::read_workspace(&scope.workspace)
                .context("Open the selected monitoring workspace.")?;
        }
        ensure!(
            scope.workspace.is_file(),
            "Choose an existing monitoring workspace."
        );
        Ok(&scope.workspace)
    }
}

fn receipt(view: &View) -> Value {
    json!({
        "contract": view.contract,
        "known_by": view.cutoff,
        "policy_version": view.policy_version,
        "input_digest": view.input_digest,
        "freshness": view.freshness,
        "latest_available_period": view.latest_available_period,
        "latest_refresh": view.latest_refresh,
        "provider_check_count": view.provider_checks.len(),
        "recent_provider_checks": view.provider_checks.iter().rev().take(12).collect::<Vec<_>>(),
        "observation_count": view.observations.len(),
        "missing_observation_count": view.observations.iter().filter(|row| row.observation.value.is_none()).count(),
        "recent_observations": view.observations.iter().rev().take(12).collect::<Vec<_>>(),
        "schedule": view.schedule,
        "threshold": view.threshold,
        "threshold_met": view.threshold_met,
        "alert_count": view.alerts.len(),
        "recent_alerts": view.alerts.iter().rev().take(12).collect::<Vec<_>>(),
    })
}

fn source_receipt(view: &beacon_core::custom_source::View) -> Value {
    json!({
        "source": view.source.id, "provider": view.source.provider,
        "series_key": view.source.series_key, "unit": view.source.unit,
        "known_by": view.cutoff, "input_digest": view.input_digest,
        "policy": view.policy, "freshness": view.freshness,
        "observation_count": view.observations.len(), "missing_values": view.missing_values,
        "unreported_periods": view.unreported_periods,
        "recent_observations": view.observations.iter().rev().take(12).collect::<Vec<_>>(),
    })
}
