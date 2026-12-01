use anyhow::{Context, Result, ensure};
use beacon_core::{
    monitoring::{
        Feed, Health, MonitorHistory, ProviderBatch, Refresh, RefreshTicket, Threshold, Window,
        public_request,
    },
    parse_cutoff,
};
use chrono::{DateTime, Datelike, NaiveDate, Utc};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::published::Snapshot;

#[derive(Deserialize)]
#[serde(tag = "operation", rename_all = "snake_case", deny_unknown_fields)]
pub(super) enum Request {
    List,
    Inspect {
        id: String,
        history: Option<MonitorHistory>,
        cutoff: Option<String>,
    },
    Configure {
        id: String,
        history: Option<MonitorHistory>,
        threshold: Option<Threshold>,
        interval: Option<u16>,
    },
    Prepare {
        id: String,
        history: Option<MonitorHistory>,
        scheduled: bool,
    },
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Check {
    history: MonitorHistory,
    started: DateTime<Utc>,
    window: Window,
    ticket: Option<RefreshTicket>,
    failure: Option<String>,
}

pub(super) fn run(request: Request) -> Result<Value> {
    Ok(match request {
        Request::List => json!(Feed::ALL.map(|feed| json!({
            "feed": feed, "contract": feed.contract(), "display_title": feed.display_title(),
            "description": feed.measure_description(),
            "direct": direct(feed), "snapshot": snapshot_feed(feed),
        }))),
        Request::Inspect {
            id,
            history,
            cutoff,
        } => {
            let at = cutoff
                .as_deref()
                .map(parse_cutoff)
                .transpose()?
                .unwrap_or_else(Utc::now);
            serde_json::to_value(pick_history(&id, history)?.as_of(at)?)?
        }
        Request::Configure {
            id,
            history,
            threshold,
            interval,
        } => {
            let mut history = pick_history(&id, history)?;
            ensure!(
                interval.is_none() || has_network_route(history.feed()),
                "This provider requires an approved connection for automatic refresh."
            );
            let now = Utc::now();
            history.set_threshold(threshold)?;
            history.evaluate_threshold(now);
            if has_network_route(history.feed()) {
                history.set_schedule(interval, now)?;
            }
            json!({"history": history, "view": history.as_of(now)?})
        }
        Request::Prepare {
            id,
            history,
            scheduled,
        } => {
            let mut history = pick_history(&id, history)?;
            let started = Utc::now();
            let through = started.date_naive();
            let window = if history.feed() == Feed::BlsCpi {
                // The public GET endpoint returns the three current calendar-year blocks.
                Window {
                    from: NaiveDate::from_ymd_opt(through.year() - 2, 1, 1).context(
                        "The consumer price request date is outside the supported calendar.",
                    )?,
                    through,
                }
            } else {
                history.window(through)
            };
            let request = provider_request(history.feed(), window)
                .context("FRED records are available as saved history. Choose Overnight reverse repos for fresh data.")?;
            let ticket = if scheduled {
                let Some(ticket) = history.claim_scheduled(started) else {
                    return Ok(Value::Null);
                };
                Some(ticket)
            } else {
                None
            };
            json!({ "history": history, "request": request, "started": started, "window": window, "ticket": ticket })
        }
    })
}

pub(super) fn finish(check: Check, data: &[u8]) -> Result<Value> {
    let Check {
        mut history,
        started,
        window,
        ticket,
        failure,
    } = check;
    let finished = Utc::now().max(started);
    if let Some(ticket) = ticket
        && !history.finish_scheduled(ticket, finished)?
    {
        return Ok(Value::Null);
    }
    let feed = history.feed();
    ensure!(has_network_route(feed), "This series is saved history.");
    let parse = || -> Result<ProviderBatch> {
        if snapshot_feed(feed) {
            Snapshot::parse(data, feed.contract().id, finished)?.monitoring(feed)
        } else {
            ensure!(
                data.len() <= 512 * 1024,
                "The response exceeds the size limit."
            );
            Ok(ProviderBatch::parse(feed, window, data, None)?)
        }
    };
    let result = match failure {
        Some(detail) => Err((Health::Unavailable, detail)),
        None => parse().map_err(|error| (Health::Rejected, error.to_string())),
    };
    match result {
        Ok(batch) => {
            history.accept(batch, started, finished, finished)?;
        }
        Err((health, detail)) => {
            history.record_failure(
                Refresh {
                    started_at: started,
                    finished_at: finished,
                    health,
                    detail,
                },
                Some(window),
            )?;
        }
    }
    Ok(json!({"history": history, "view": history.as_of(finished)?}))
}

fn pick_history(id: &str, history: Option<MonitorHistory>) -> Result<MonitorHistory> {
    let feed: Feed = id.parse()?;
    let history = history.unwrap_or_else(|| MonitorHistory::new(feed));
    ensure!(
        history.feed() == feed,
        "The cached series has the wrong identity."
    );
    Ok(history)
}

fn direct(feed: Feed) -> bool {
    matches!(
        feed,
        Feed::EcbEstr
            | Feed::EcbBankLcr
            | Feed::EcbBankCet1
            | Feed::EcbBankNpl
            | Feed::BisCreditRatio
            | Feed::BisCreditGap
            | Feed::NyFedSofr
            | Feed::NyFedSofr99
            | Feed::NyFedEffr
            | Feed::NyFedObfr
            | Feed::NyFedOvernightRrp
            | Feed::BlsCpi
            | Feed::FdicChaseDeposits
            | Feed::WorldBankUsBankCredit
            | Feed::CftcTreasuryNetShort
            | Feed::OfrDvpOvernight
            | Feed::OfrDvpOver30
            | Feed::OfrDvpOvernightFinal
            | Feed::OfrDvpOver30Final
    )
}

fn snapshot_feed(feed: Feed) -> bool {
    matches!(
        feed,
        Feed::BoeBankRate | Feed::BoeSonia | Feed::ImfUsHouseholdDebt
    )
}

fn has_network_route(feed: Feed) -> bool {
    direct(feed) || snapshot_feed(feed)
}

fn provider_request(feed: Feed, window: Window) -> Option<Value> {
    let Window { from, through } = window;
    Some(match feed {
        Feed::EcbEstr => json!({
            "url": "https://data-api.ecb.europa.eu/service/data/EST/B.EU000A2X2A25.WT",
            "parameters": {"startPeriod": from, "endPeriod": through, "format": "csvdata"},
        }),
        Feed::BisCreditRatio | Feed::BisCreditGap => {
            let key = if feed == Feed::BisCreditRatio {
                "Q.US.P.A.A"
            } else {
                "Q.US.P.A.C"
            };
            json!({
                "url": format!("https://stats.bis.org/api/v1/data/BIS,WS_CREDIT_GAP,1.0/{key}"),
                "parameters": {"startPeriod": quarter(from), "endPeriod": quarter(through), "format": "csv"},
                "accept": "application/vnd.sdmx.data+csv;version=2.0.0",
            })
        }
        Feed::NyFedSofr | Feed::NyFedSofr99 | Feed::NyFedEffr | Feed::NyFedObfr => {
            let kind = match feed {
                Feed::NyFedEffr => "unsecured/effr",
                Feed::NyFedObfr => "unsecured/obfr",
                _ => "secured/sofr",
            };
            json!({
                "url": format!("https://markets.newyorkfed.org/api/rates/{kind}/search.json"),
                "parameters": {"startDate": from.format("%m/%d/%Y").to_string(), "endDate": through.format("%m/%d/%Y").to_string(), "type": "rate"},
            })
        }
        Feed::BlsCpi => json!({
            "url": "https://api.bls.gov/publicAPI/v1/timeseries/data/CUUR0000SA0",
            "parameters": {},
        }),
        Feed::BoeBankRate | Feed::BoeSonia | Feed::ImfUsHouseholdDebt => json!({
            "url": format!("./public-feeds/{}.json", feed.contract().id),
            "parameters": {},
            "accept": "application/json",
            "snapshot": true,
        }),
        Feed::FdicChaseDeposits
        | Feed::WorldBankUsBankCredit
        | Feed::CftcTreasuryNetShort
        | Feed::EcbBankLcr
        | Feed::EcbBankCet1
        | Feed::EcbBankNpl
        | Feed::NyFedOvernightRrp
        | Feed::OfrDvpOvernight
        | Feed::OfrDvpOver30
        | Feed::OfrDvpOvernightFinal
        | Feed::OfrDvpOver30Final => {
            json!(public_request(feed, window)?)
        }
        Feed::FredRrp => return None,
    })
}

fn quarter(date: NaiveDate) -> String {
    format!("{:04}-Q{}", date.year(), (date.month() - 1) / 3 + 1)
}
