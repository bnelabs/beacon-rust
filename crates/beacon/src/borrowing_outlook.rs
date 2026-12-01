use std::collections::BTreeSet;
use std::path::PathBuf;
use std::thread;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, ensure};
use beacon_core::outlook::bank_balance::{self, Archive, Release};
use beacon_core::outlook::discount_window;
use beacon_core::parse_cutoff;
use beacon_core::primary_credit::{Calendar, MAX_CALENDAR_BYTES};
use chrono::{Datelike, NaiveDate, Utc};
use clap::Subcommand;
use serde::Serialize;

use crate::{
    export, fed_borrowing,
    monitoring::{provider_agent, response_body_limited},
    print_json,
    store::read_bounded,
};

const REQUEST_INTERVAL: Duration = Duration::from_secs(1);

#[derive(Subcommand)]
pub(crate) enum Command {
    /// Collect dated US bank balance sheets from the Federal Reserve.
    Collect {
        #[arg(long)]
        from: NaiveDate,
        #[arg(long)]
        through: NaiveDate,
        /// Also check a dated copy that the official calendar does not list.
        #[arg(long, value_name = "YYYY-MM-DD")]
        include_date: Vec<NaiveDate>,
        /// Read an earlier archive and check the remaining releases.
        #[arg(long)]
        archive: Option<PathBuf>,
        #[arg(long, value_name = "NEW_FILE")]
        output: PathBuf,
    },
    /// Fit rolling boosted trees and score a fixed historical test offline.
    Study {
        #[arg(long)]
        banks: PathBuf,
        #[arg(long)]
        credit: PathBuf,
        #[arg(long, value_name = "NEW_FILE")]
        output: PathBuf,
    },
    /// Record a research forecast before its Wednesday begins in New York.
    Issue {
        #[arg(long)]
        banks: PathBuf,
        #[arg(long)]
        credit: PathBuf,
        #[arg(long)]
        target: NaiveDate,
        #[arg(long, value_name = "NEW_FILE")]
        output: PathBuf,
    },
    /// Check the saved forecasts and score outcomes the workspace has received.
    Score {
        /// Each directory contains forecast-receipt.json, banks.json and primary-credit.json.
        #[arg(long, required = true, value_name = "DIRECTORY")]
        issued: Vec<PathBuf>,
        /// A separate archive of the original Fed releases used for grading.
        #[arg(long)]
        outcomes: PathBuf,
        /// Grade the releases known by this UTC date or timestamp. Defaults to now.
        #[arg(long)]
        cutoff: Option<String>,
        #[arg(long, value_name = "NEW_FILE")]
        output: PathBuf,
    },
}

pub(crate) fn run(command: Command) -> Result<()> {
    match command {
        Command::Collect {
            from,
            through,
            include_date,
            archive,
            output,
        } => {
            let releases = archive
                .as_deref()
                .map(open_banks)
                .transpose()?
                .map(|archive| archive.releases)
                .unwrap_or_default();
            let (archive, collection) = collect(releases, from, through, include_date)?;
            export::write_json(&archive, &output)?;
            print_json(&collection)
        }
        Command::Study {
            banks,
            credit,
            output,
        } => {
            let banks = open_banks(&banks)?;
            let credit = fed_borrowing::open(&credit)?;
            let study = discount_window::study(&credit, &banks)?;
            export::write_json(&study, &output)
        }
        Command::Issue {
            banks,
            credit,
            target,
            output,
        } => {
            let banks = open_banks(&banks)?;
            let credit = fed_borrowing::open(&credit)?;
            let receipt = discount_window::issue(&credit, &banks, target, Utc::now())?;
            export::write_json(&receipt, &output)
        }
        Command::Score {
            issued,
            outcomes,
            cutoff,
            output,
        } => {
            let now = Utc::now();
            let cutoff = cutoff
                .as_deref()
                .map(parse_cutoff)
                .transpose()?
                .unwrap_or(now);
            ensure!(cutoff <= now, "The grading cutoff is in the future.");
            let outcomes = fed_borrowing::open(&outcomes)?;
            score(&issued, &outcomes, cutoff, &output)
        }
    }
}

fn score(
    issued: &[PathBuf],
    outcomes: &beacon_core::primary_credit::Archive,
    cutoff: chrono::DateTime<Utc>,
    output: &std::path::Path,
) -> Result<()> {
    ensure!(
        (1..=discount_window::MAX_RECEIPTS).contains(&issued.len()),
        "Choose between 1 and 1,040 forecast directories."
    );
    let receipts: Vec<_> = issued
        .iter()
        .map(|directory| {
            read_bounded(
                &directory.join("forecast-receipt.json"),
                discount_window::MAX_RECEIPT_BYTES as u64,
            )
        })
        .collect::<Result<_>>()?;
    let mut verified = Vec::with_capacity(issued.len());
    for (directory, receipt) in issued.iter().zip(&receipts) {
        let banks = open_banks(&directory.join("banks.json"))?;
        let credit = fed_borrowing::open(&directory.join("primary-credit.json"))?;
        verified.push(discount_window::verify_issuance(receipt, &credit, &banks)?);
    }
    let review = discount_window::grade(&verified, outcomes, cutoff)?;
    export::write_json(&review, output)
}

fn open_banks(path: &std::path::Path) -> Result<Archive> {
    Ok(Archive::read(&read_bounded(
        path,
        bank_balance::MAX_ARCHIVE_BYTES as u64,
    )?)?)
}

#[derive(Serialize)]
struct Collection {
    calendar: Calendar,
    included_dates: Vec<NaiveDate>,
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
    mut included_dates: Vec<NaiveDate>,
) -> Result<(Archive, Collection)> {
    ensure!(
        from.year() >= 2018
            && included_dates.len() <= 12
            && included_dates
                .iter()
                .all(|date| (from..=through).contains(date)),
        "Choose a range from 2018 onward and up to 12 additional dates inside it."
    );
    included_dates.sort_unstable();
    included_dates.dedup();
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
    let dates: BTreeSet<_> = calendar
        .release_dates
        .iter()
        .chain(&included_dates)
        .copied()
        .collect();
    let total = dates.len();
    for (index, date) in dates.into_iter().enumerate() {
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
        included_dates,
        release_count: archive.releases.len(),
        input_sha256: archive.input_sha256.clone(),
        unavailable,
    };
    Ok((archive, collection))
}
