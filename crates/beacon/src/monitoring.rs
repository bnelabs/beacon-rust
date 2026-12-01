use std::path::Path;
use std::time::Duration;

use anyhow::Result;
use beacon_core::monitoring::{
    Direction, FRED_GRAPH_LIMIT, Feed, Health, ProviderBatch, Refresh, RefreshTicket, Threshold,
    View, Window, fred_graph_request, public_request,
};
use chrono::{DateTime, Datelike, NaiveDate, Utc};
use ureq::tls::{RootCerts, TlsConfig, TlsProvider};
use ureq::{Agent, Body, http::Response};

use crate::store::Store;

const MAX_BYTES: u64 = 512 * 1024;
const REQUEST_TIMEOUT: Duration = Duration::from_secs(10);
#[cfg(target_os = "macos")]
const KEYCHAIN_SERVICE: &str = "com.bnelabs.beacon-rust.fred";

pub fn views(db: &Path, feeds: &[Feed], cutoff: DateTime<Utc>) -> Result<Vec<View>> {
    let store = Store::open(db)?;
    feeds
        .iter()
        .map(|&feed| Ok(store.history(feed)?.as_of(cutoff)?))
        .collect()
}

#[cfg(target_os = "macos")]
pub(crate) fn cached_views(db: &Path, feeds: &[Feed], cutoff: DateTime<Utc>) -> Result<Vec<View>> {
    Store::readonly_monitor_histories(db, feeds)?
        .iter()
        .map(|history| Ok(history.as_of(cutoff)?))
        .collect()
}

pub fn set_threshold(db: &Path, feed: Feed, rule: Option<Threshold>) -> Result<()> {
    Store::open(db)?.update_history(feed, |history| {
        history.set_threshold(rule)?;
        history.evaluate_threshold(Utc::now());
        Ok(())
    })
}

pub fn set_schedule(db: &Path, feed: Feed, hours: Option<u16>) -> Result<()> {
    Store::open(db)?.update_history(feed, |history| Ok(history.set_schedule(hours, Utc::now())?))
}

pub(crate) fn threshold_rule(
    above: Option<f64>,
    below: Option<f64>,
    clear: bool,
) -> Result<Option<Threshold>> {
    match (above, below, clear) {
        (Some(amount), None, false) => Ok(Some(Threshold {
            direction: Direction::AtOrAbove,
            amount,
        })),
        (None, Some(amount), false) => Ok(Some(Threshold {
            direction: Direction::AtOrBelow,
            amount,
        })),
        (None, None, true) => Ok(None),
        _ => anyhow::bail!(
            "Choose one action: set a threshold at or above a value, set it at or below a value, or clear it."
        ),
    }
}

pub(crate) fn schedule_interval(hours: Option<u16>, off: bool) -> Result<Option<u16>> {
    match (hours, off) {
        (Some(hours), false) => Ok(Some(hours)),
        (None, true) => Ok(None),
        _ => anyhow::bail!("Choose an interval in hours or turn off automatic refresh."),
    }
}

pub fn refresh(db: &Path, feeds: &[Feed]) -> Result<Vec<View>> {
    let agent = provider_agent();
    for &feed in feeds {
        refresh_feed(db, feed, None, |window| fetch(&agent, feed, window))?;
    }
    views(db, feeds, Utc::now())
}

#[cfg(target_os = "macos")]
pub(crate) fn refresh_if_due(db: &Path, feed: Feed) -> Result<()> {
    run_if_due(db, feed, |window| fetch(&provider_agent(), feed, window))
}

#[cfg(any(test, target_os = "macos"))]
fn run_if_due(
    db: &Path,
    feed: Feed,
    request: impl FnOnce(Window) -> FetchResult<Payload>,
) -> Result<()> {
    let ticket =
        Store::open(db)?.update_history(feed, |history| Ok(history.claim_scheduled(Utc::now())))?;
    if let Some(ticket) = ticket {
        refresh_feed(db, feed, Some(ticket), request)?;
    }
    Ok(())
}

fn refresh_feed(
    db: &Path,
    feed: Feed,
    ticket: Option<RefreshTicket>,
    request: impl FnOnce(Window) -> FetchResult<Payload>,
) -> Result<()> {
    let started = ticket.map_or_else(Utc::now, |ticket| ticket.started_at);
    let window = Store::open(db)?.history(feed)?.window(started.date_naive());
    let response = request(window);
    let received = Utc::now().max(started);
    let certified = response.and_then(|payload| {
        match payload {
            Payload::Standard(data, metadata) => {
                ProviderBatch::parse(feed, window, &data, metadata.as_deref())
            }
            Payload::FredGraph(data, page) => ProviderBatch::parse_fred_graph(window, &data, &page),
        }
        .map_err(|error| (Health::Rejected, error.to_string()))
    });
    let finished = Utc::now().max(received);
    Store::open(db)?.update_history(feed, |history| {
        if let Some(ticket) = ticket
            && !history.finish_scheduled(ticket, finished)?
        {
            return Ok(());
        }
        match certified {
            Ok(batch) => {
                history.accept(batch, started, received, finished)?;
            }
            Err((health, detail)) => {
                history.record_failure(Refresh {
                    started_at: started,
                    finished_at: finished,
                    health,
                    detail,
                })?;
            }
        }
        Ok(())
    })
}

pub(crate) fn provider_agent() -> Agent {
    Agent::config_builder()
        .https_only(true)
        .max_redirects(0)
        .timeout_global(Some(REQUEST_TIMEOUT))
        .user_agent(concat!("BEACON-Rust/", env!("CARGO_PKG_VERSION")))
        .tls_config(
            TlsConfig::builder()
                .provider(TlsProvider::NativeTls)
                .root_certs(RootCerts::PlatformVerifier)
                .build(),
        )
        .build()
        .new_agent()
}

pub(crate) type FetchResult<T> = std::result::Result<T, (Health, String)>;

enum Payload {
    Standard(Vec<u8>, Option<Vec<u8>>),
    FredGraph(Vec<u8>, Vec<u8>),
}

fn fetch(agent: &Agent, feed: Feed, window: Window) -> FetchResult<Payload> {
    let from = window.from.to_string();
    let through = window.through.to_string();
    match feed {
        Feed::FredRrp => {
            let Some(key) = fred_key() else {
                let request = fred_graph_request(window)
                    .map_err(|error| (Health::Rejected, error.to_string()))?;
                let page = response_body_limited(
                    agent
                        .get(feed.contract().source_url)
                        .header("Accept", "text/html")
                        .call(),
                    FRED_GRAPH_LIMIT as u64,
                )?;
                let data = response_body_limited(
                    agent
                        .get(request.url)
                        .query_pairs(request.parameters)
                        .header("Accept", request.accept)
                        .call(),
                    FRED_GRAPH_LIMIT as u64,
                )?;
                return Ok(Payload::FredGraph(data, page));
            };
            let common = [
                ("series_id", feed.contract().series_key),
                ("file_type", "json"),
                ("api_key", key.as_str()),
            ];
            let metadata = response_body(
                agent
                    .get("https://api.stlouisfed.org/fred/series")
                    .query_pairs(common)
                    .call(),
            )?;
            let observations = response_body(
                agent
                    .get("https://api.stlouisfed.org/fred/series/observations")
                    .query_pairs(common)
                    .query("observation_start", &from)
                    .query("observation_end", &through)
                    .query("units", "lin")
                    .query("output_type", "1")
                    .query("limit", "100")
                    .call(),
            )?;
            Ok(Payload::Standard(observations, Some(metadata)))
        }
        Feed::EcbEstr => {
            let call = agent
                .get("https://data-api.ecb.europa.eu/service/data/EST/B.EU000A2X2A25.WT")
                .query("startPeriod", &from)
                .query("endPeriod", &through)
                .query("format", "csvdata")
                .call();
            Ok(Payload::Standard(response_body(call)?, None))
        }
        Feed::BisCreditRatio | Feed::BisCreditGap => {
            let url = match feed {
                Feed::BisCreditRatio => {
                    "https://stats.bis.org/api/v1/data/BIS,WS_CREDIT_GAP,1.0/Q.US.P.A.A"
                }
                _ => "https://stats.bis.org/api/v1/data/BIS,WS_CREDIT_GAP,1.0/Q.US.P.A.C",
            };
            let call = agent
                .get(url)
                .header("Accept", "application/vnd.sdmx.data+csv;version=2.0.0")
                .query("startPeriod", quarter(window.from))
                .query("endPeriod", quarter(window.through))
                .query("format", "csv")
                .call();
            Ok(Payload::Standard(response_body(call)?, None))
        }
        Feed::NyFedSofr | Feed::NyFedSofr99 | Feed::NyFedEffr | Feed::NyFedObfr => {
            let kind = match feed {
                Feed::NyFedEffr => "unsecured/effr",
                Feed::NyFedObfr => "unsecured/obfr",
                _ => "secured/sofr",
            };
            let url = format!("https://markets.newyorkfed.org/api/rates/{kind}/search.json");
            let from = window.from.format("%m/%d/%Y").to_string();
            let through = window.through.format("%m/%d/%Y").to_string();
            let call = agent
                .get(&url)
                .query("startDate", &from)
                .query("endDate", &through)
                .query("type", "rate")
                .call();
            Ok(Payload::Standard(response_body(call)?, None))
        }
        Feed::BoeBankRate | Feed::BoeSonia => {
            let from = window.from.format("%d/%b/%Y").to_string();
            let through = window.through.format("%d/%b/%Y").to_string();
            let call = agent
                .get("https://www.bankofengland.co.uk/boeapps/database/_iadb-fromshowcolumns.asp")
                .query("csv.x", "yes")
                .query("Datefrom", &from)
                .query("Dateto", &through)
                .query("SeriesCodes", feed.contract().series_key)
                .query("CSVF", "TN")
                .query("UsingCodes", "Y")
                .query("VPD", "Y")
                .call();
            Ok(Payload::Standard(response_body(call)?, None))
        }
        Feed::BlsCpi => {
            let payload = serde_json::json!({
                "seriesid": [feed.contract().series_key],
                "startyear": window.from.year().to_string(),
                "endyear": window.through.year().to_string()
            })
            .to_string();
            let call = agent
                .post("https://api.bls.gov/publicAPI/v1/timeseries/data/")
                .header("Content-Type", "application/json")
                .send(payload.as_bytes());
            Ok(Payload::Standard(response_body(call)?, None))
        }
        Feed::FdicChaseDeposits | Feed::WorldBankUsBankCredit | Feed::CftcTreasuryNetShort => {
            let request = public_request(feed, window).expect("bounded public feed");
            let call = agent
                .get(request.url)
                .query_pairs(request.parameters)
                .header("Accept", "application/json")
                .call();
            Ok(Payload::Standard(response_body(call)?, None))
        }
        Feed::ImfUsHouseholdDebt => {
            let request = public_request(feed, window).expect("fixed IMF feed");
            // DataMapper accepts the full project identity in this header.
            let call = agent
                .get(request.url)
                .header(
                    "User-Agent",
                    concat!(
                        "BEACON-Rust/",
                        env!("CARGO_PKG_VERSION"),
                        " (https://github.com/bnelabs/beacon-rust)"
                    ),
                )
                .header("Accept", "application/json")
                .call();
            Ok(Payload::Standard(response_body(call)?, None))
        }
    }
}

pub(crate) fn response_body(
    response: std::result::Result<Response<Body>, ureq::Error>,
) -> FetchResult<Vec<u8>> {
    response_body_limited(response, MAX_BYTES)
}

pub(crate) fn response_body_limited(
    response: std::result::Result<Response<Body>, ureq::Error>,
    limit: u64,
) -> FetchResult<Vec<u8>> {
    let mut response = response.map_err(|error| {
        (
            Health::Unavailable,
            match error {
                ureq::Error::StatusCode(code) => format!("Provider returned HTTP {code}."),
                ureq::Error::Timeout(_) => "Provider request timed out.".into(),
                _ => "Could not reach the provider over HTTPS.".into(),
            },
        )
    })?;
    if !response.status().is_success() {
        return Err((
            Health::Unavailable,
            format!("Provider returned HTTP {}.", response.status().as_u16()),
        ));
    }
    response
        .body_mut()
        .with_config()
        .limit(limit)
        .read_to_vec()
        .map_err(|_| {
            (
                Health::Unavailable,
                "Provider response was interrupted or exceeded its size limit.".into(),
            )
        })
}

fn quarter(date: NaiveDate) -> String {
    format!("{:04}-Q{}", date.year(), (date.month() - 1) / 3 + 1)
}

fn key_is_valid(key: &str) -> bool {
    key.len() == 32
        && key
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit())
}

fn fred_key() -> Option<String> {
    #[cfg(target_os = "macos")]
    if let Ok(key) = security_framework::passwords::get_generic_password(KEYCHAIN_SERVICE, "fred")
        && let Ok(key) = String::from_utf8(key)
        && key_is_valid(&key)
    {
        return Some(key);
    }
    std::env::var("FRED_API_KEY")
        .ok()
        .filter(|key| key_is_valid(key))
}

#[cfg(target_os = "macos")]
pub fn save_fred_key(key: &str) -> Result<()> {
    let key = key.trim();
    if !key_is_valid(key) {
        anyhow::bail!("FRED keys contain 32 lowercase letters or numbers.");
    }
    security_framework::passwords::set_generic_password(KEYCHAIN_SERVICE, "fred", key.as_bytes())
        .map_err(|_| anyhow::anyhow!("macOS Keychain could not save the FRED key."))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scheduled_refresh_commits_the_next_due_time_and_new_alert_together() {
        let folder = tempfile::tempdir().unwrap();
        let db = folder.path().join("test.redb");
        let feed = Feed::NyFedSofr;
        let cutoff = Utc::now();
        set_threshold(&db, feed, threshold_rule(Some(3.0), None, false).unwrap()).unwrap();
        set_schedule(&db, feed, Some(2)).unwrap();
        run_if_due(&db, feed, |window| {
            let json = serde_json::json!({
                "refRates": [{"effectiveDate": window.through, "type": "SOFR", "percentRate": 3.13}],
            });
            Ok(Payload::Standard(serde_json::to_vec(&json).unwrap(), None))
        }).unwrap();
        let history = Store::readonly_monitor_history(&db, feed).unwrap();
        let state = history.as_of(Utc::now()).unwrap();
        let schedule = state.schedule.unwrap();
        let finished = schedule.last_check.unwrap().finished_at.unwrap();
        assert_eq!(schedule.due_at, finished + chrono::TimeDelta::hours(2));
        assert_eq!(state.observations.len(), 1);
        assert_eq!(state.alerts.len(), 1);
        assert!(history.as_of(cutoff).unwrap().alerts.is_empty());
        run_if_due(&db, feed, |_| {
            panic!("the completed slot must not fetch again")
        })
        .unwrap();
        assert!(Store::archive_existing(&db).is_ok());
    }
}
