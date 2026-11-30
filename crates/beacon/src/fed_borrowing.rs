use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, ensure};
use beacon_core::primary_credit::{
    self, Archive, CALENDAR_URL, Calendar, MAX_ARCHIVE_BYTES, MAX_CALENDAR_BYTES, MAX_HTML_BYTES,
    Release,
};
use chrono::{DateTime, NaiveDate, Utc};
use serde::Serialize;
use ureq::Agent;

use crate::monitoring::{provider_agent, response_body_limited};
use crate::store::read_bounded;

const MAX_BATCH: usize = 12;
const RELEASE_REQUEST_INTERVAL: Duration = Duration::from_secs(1);

pub(crate) fn sample(mut archive: Archive) -> Result<Archive> {
    let bytes = include_bytes!("../../../fixtures/primary-credit/fed-march-2023.json");
    archive.merge(Archive::read(bytes)?)?;
    Ok(archive)
}

pub(crate) fn open(path: &Path) -> Result<Archive> {
    Ok(Archive::read(&read_bounded(
        path,
        MAX_ARCHIVE_BYTES as u64,
    )?)?)
}

pub(crate) fn import(mut archive: Archive, paths: &[PathBuf]) -> Result<Archive> {
    ensure!(
        (1..=MAX_BATCH).contains(&paths.len()),
        "Choose between 1 and {MAX_BATCH} dated Fed HTML files at a time."
    );
    for path in paths {
        let bytes = read_bounded(path, MAX_HTML_BYTES as u64)?;
        let release = Release::from_html(&bytes, None, Utc::now())
            .with_context(|| format!("Read {}", path.display()))?;
        archive.insert(release)?;
    }
    Ok(archive)
}

pub(crate) fn collect(mut archive: Archive, dates: &[NaiveDate]) -> Result<Archive> {
    ensure!(
        (1..=MAX_BATCH).contains(&dates.len()),
        "Choose between 1 and {MAX_BATCH} Fed release dates at a time."
    );
    let mut days = dates.to_vec();
    days.sort_unstable();
    days.dedup();
    ensure!(
        days.len() == dates.len(),
        "Choose each Fed release date once."
    );
    ensure!(
        days.iter().all(
            |date| *date >= "2003-01-08".parse::<NaiveDate>().expect("valid date")
                && *date <= Utc::now().date_naive()
        ),
        "Choose published Fed release dates from 2003 onward."
    );
    let agent = provider_agent();
    for date in days {
        archive.insert(fetch_release(&agent, date, |bytes, date, receipt| {
            Release::from_html(bytes, Some(date), receipt)
        })?)?;
    }
    Ok(archive)
}

fn fetch_release(
    agent: &Agent,
    date: NaiveDate,
    parse: impl FnOnce(&[u8], NaiveDate, DateTime<Utc>) -> beacon_core::Result<Release>,
) -> Result<Release> {
    let response = agent
        .get(&primary_credit::release_url(date))
        .header("Accept", "text/html")
        .call();
    let bytes = response_body_limited(response, MAX_HTML_BYTES as u64)
        .map_err(|(_, message)| anyhow::anyhow!(message))
        .with_context(|| format!("Collect the Fed release dated {date}"))?;
    parse(&bytes, date, Utc::now()).with_context(|| format!("Read the Fed release dated {date}"))
}

#[derive(Serialize)]
pub(crate) struct Collection {
    pub calendar: Calendar,
    pub previously_saved: usize,
    pub added: usize,
    pub unavailable: Vec<Unavailable>,
}

#[derive(Serialize)]
pub(crate) struct Unavailable {
    pub released_on: NaiveDate,
    pub reason: String,
}

pub(crate) fn collect_range(
    mut archive: Archive,
    from: NaiveDate,
    through: NaiveDate,
    mut progress: impl FnMut(usize, usize),
) -> Result<(Archive, Collection)> {
    let agent = provider_agent();
    let response = agent
        .get(CALENDAR_URL)
        .header("Accept", "application/json")
        .call();
    let bytes = response_body_limited(response, MAX_CALENDAR_BYTES as u64)
        .map_err(|(_, message)| anyhow::anyhow!(message))
        .context("Read the official Fed release calendar")?;
    let calendar = Calendar::from_json(&bytes, from, through, Utc::now())?;
    let known: BTreeSet<_> = archive
        .releases
        .iter()
        .map(|item| item.calendar_date.unwrap_or(item.released_on))
        .collect();
    let mut previous_request: Option<Instant> = None;
    let mut previously_saved = 0;
    let mut added = 0;
    let mut unavailable = Vec::new();
    for (index, &date) in calendar.release_dates.iter().enumerate() {
        if known.contains(&date) {
            previously_saved += 1;
        } else {
            if let Some(time) = previous_request {
                thread::sleep(RELEASE_REQUEST_INTERVAL.saturating_sub(time.elapsed()));
            }
            previous_request = Some(Instant::now());
            match fetch_release(&agent, date, Release::from_calendar_html)
                .and_then(|release| archive.insert(release).map_err(Into::into))
            {
                Ok(()) => added += 1,
                Err(error) => unavailable.push(Unavailable {
                    released_on: date,
                    reason: format!("{error:#}"),
                }),
            }
        }
        progress(index + 1, calendar.release_dates.len());
    }
    Ok((
        archive,
        Collection {
            calendar,
            previously_saved,
            added,
            unavailable,
        },
    ))
}
