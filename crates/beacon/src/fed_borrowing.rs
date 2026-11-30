use std::path::{Path, PathBuf};

use anyhow::{Context, Result, ensure};
use beacon_core::primary_credit::{self, Archive, MAX_ARCHIVE_BYTES, MAX_HTML_BYTES, Release};
use chrono::{NaiveDate, Utc};

use crate::monitoring::{provider_agent, response_body_limited};
use crate::store::read_bounded;

const MAX_BATCH: usize = 12;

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
        let response = agent
            .get(&primary_credit::release_url(date))
            .header("Accept", "text/html")
            .call();
        let bytes = response_body_limited(response, MAX_HTML_BYTES as u64)
            .map_err(|(_, message)| anyhow::anyhow!(message))
            .with_context(|| format!("Collect the Fed release dated {date}"))?;
        archive.insert(Release::from_html(&bytes, Some(date), Utc::now())?)?;
    }
    Ok(archive)
}
