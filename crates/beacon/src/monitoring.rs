use std::path::Path;
use std::time::Duration;

use anyhow::Result;
use beacon_core::monitoring::{Feed, Health, ProviderBatch, Refresh, Threshold, View, Window};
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

pub fn set_threshold(db: &Path, feed: Feed, rule: Option<Threshold>) -> Result<()> {
    Store::open(db)?.update_history(feed, |history| Ok(history.set_threshold(rule)?))
}

pub fn refresh(db: &Path, feeds: &[Feed]) -> Result<Vec<View>> {
    let agent = provider_agent();
    for &feed in feeds {
        let started = Utc::now();
        let window = Store::open(db)?.history(feed)?.window(started.date_naive());
        let response = fetch(&agent, feed, window);
        let received = Utc::now().max(started);
        let certified = response.and_then(|(data, metadata)| {
            ProviderBatch::parse(feed, window, &data, metadata.as_deref())
                .map_err(|error| (Health::Rejected, error.to_string()))
        });
        let finished = Utc::now().max(received);
        Store::open(db)?.update_history(feed, |history| {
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
        })?;
    }
    views(db, feeds, Utc::now())
}

pub(crate) fn provider_agent() -> Agent {
    Agent::config_builder()
        .https_only(true)
        .max_redirects(0)
        .timeout_global(Some(REQUEST_TIMEOUT))
        .user_agent("BEACON-Rust/0.1")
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

fn fetch(agent: &Agent, feed: Feed, window: Window) -> FetchResult<(Vec<u8>, Option<Vec<u8>>)> {
    let from = window.from.to_string();
    let through = window.through.to_string();
    match feed {
        Feed::FredRrp => {
            let key = fred_key().ok_or_else(|| {
                (
                    Health::CredentialsRequired,
                    "Add a FRED API key to refresh this feed.".into(),
                )
            })?;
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
            Ok((observations, Some(metadata)))
        }
        Feed::EcbEstr => {
            let call = agent
                .get("https://data-api.ecb.europa.eu/service/data/EST/B.EU000A2X2A25.WT")
                .query("startPeriod", &from)
                .query("endPeriod", &through)
                .query("format", "csvdata")
                .call();
            Ok((response_body(call)?, None))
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
            Ok((response_body(call)?, None))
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
            Ok((response_body(call)?, None))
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
            Ok((response_body(call)?, None))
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
            Ok((response_body(call)?, None))
        }
    }
}

pub(crate) fn response_body(
    response: std::result::Result<Response<Body>, ureq::Error>,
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
        .limit(MAX_BYTES)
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
