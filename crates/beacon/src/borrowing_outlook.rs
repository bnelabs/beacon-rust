use std::collections::BTreeSet;
use std::path::PathBuf;
use std::thread;
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use beacon_core::outlook::bank_balance::{self, Archive, Release};
use beacon_core::primary_credit::{Calendar, MAX_CALENDAR_BYTES};
use chrono::{NaiveDate, Utc};
use clap::Subcommand;
use serde::Serialize;

use crate::monitoring::{provider_agent, response_body_limited};

const REQUEST_INTERVAL: Duration = Duration::from_secs(1);

#[derive(Subcommand)]
pub(crate) enum Command {
    /// Collect dated US bank balance sheets from the Federal Reserve.
    Collect {
        #[arg(long)]
        from: NaiveDate,
        #[arg(long)]
        through: NaiveDate,
        /// Read an earlier archive and check the remaining releases.
        #[arg(long)]
        archive: Option<PathBuf>,
        #[arg(long, value_name = "NEW_FILE")]
        output: PathBuf,
    },
}

pub(crate) fn run(command: Command) -> Result<()> {
    match command {
        Command::Collect {
            from,
            through,
            archive,
            output,
        } => {
            let releases = archive
                .as_deref()
                .map(|path| {
                    let bytes =
                        crate::store::read_bounded(path, bank_balance::MAX_ARCHIVE_BYTES as u64)?;
                    Ok::<_, anyhow::Error>(Archive::read(&bytes)?.releases)
                })
                .transpose()?
                .unwrap_or_default();
            let (archive, collection) = collect(releases, from, through)?;
            crate::export::write_json(&archive, &output)?;
            crate::print_json(&collection)
        }
    }
}

#[derive(Serialize)]
struct Collection {
    calendar: Calendar,
    release_count: usize,
    input_sha256: String,
    unavailable: Vec<Unavailable>,
}

#[derive(Serialize)]
struct Unavailable {
    date: NaiveDate,
    reason: String,
}

fn collect(
    mut releases: Vec<Release>,
    from: NaiveDate,
    through: NaiveDate,
) -> Result<(Archive, Collection)> {
    let agent = provider_agent();
    let response = agent
        .get(bank_balance::CALENDAR_URL)
        .header("Accept", "application/json")
        .call();
    let bytes = response_body_limited(response, MAX_CALENDAR_BYTES as u64)
        .map_err(|(_, message)| anyhow::anyhow!(message))
        .context("Read the official H.8 calendar")?;
    let calendar = Calendar::from_json(&bytes, from, through, Utc::now())?;
    let existing: BTreeSet<_> = releases.iter().map(|release| release.listed_on).collect();
    let mut last_request: Option<Instant> = None;
    let mut unavailable = Vec::new();
    let total = calendar.release_dates.len();
    for (index, &date) in calendar.release_dates.iter().enumerate() {
        if !existing.contains(&date) {
            if let Some(previous) = last_request {
                thread::sleep(REQUEST_INTERVAL.saturating_sub(previous.elapsed()));
            }
            last_request = Some(Instant::now());
            let response = agent
                .get(&bank_balance::release_url(date))
                .header("Accept", "text/html")
                .call();
            let result = response_body_limited(response, bank_balance::MAX_HTML_BYTES as u64)
                .map_err(|(_, message)| message)
                .and_then(|bytes| {
                    Release::from_html(&bytes, date, Utc::now()).map_err(|error| error.to_string())
                });
            match result {
                Ok(release) => releases.push(release),
                Err(reason) => unavailable.push(Unavailable { date, reason }),
            }
        }
        if (index + 1).is_multiple_of(25) || index + 1 == total {
            eprintln!(
                "{}/{total} · Checking dated US bank balance sheets",
                index + 1
            );
        }
    }
    let archive = Archive::new(releases)?;
    let collection = Collection {
        calendar,
        release_count: archive.releases.len(),
        input_sha256: archive.input_sha256.clone(),
        unavailable,
    };
    Ok((archive, collection))
}
