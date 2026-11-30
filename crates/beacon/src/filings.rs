use std::path::Path;

use anyhow::{Result, anyhow, bail};
use beacon_core::filings::{Cik, Imported, MAX_BYTES, Origin, View};
use chrono::{DateTime, Utc};
use serde::Serialize;

use crate::monitoring::{provider_agent, response_body_limited};
use crate::store::{Store, read_bounded};

#[derive(Serialize)]
pub(crate) struct ResultView {
    pub imported: Imported,
    pub view: View,
}

pub(crate) fn status(db: &Path, cik: Option<Cik>, cutoff: DateTime<Utc>) -> Result<View> {
    Ok(Store::open(db)?.filings()?.as_of(cik, cutoff))
}

pub(crate) fn import(db: &Path, path: &Path, cik: Option<Cik>, older: bool) -> Result<ResultView> {
    if !std::fs::metadata(path)?.is_file() {
        bail!("Choose a regular EDGAR JSON file.");
    }
    let bytes = read_bounded(path, MAX_BYTES as u64)?;
    let name = if older {
        Some(
            path.file_name()
                .and_then(|name| name.to_str())
                .ok_or_else(|| anyhow!("Choose a listed EDGAR file by its original name."))?,
        )
    } else {
        None
    };
    save(db, cik, name, &bytes, Origin::ImportedFile, Utc::now())
}

pub(crate) fn refresh(db: &Path, cik: Cik, older: Option<&str>) -> Result<ResultView> {
    let url = if let Some(older) = older {
        Store::open(db)?.filings()?.older_file_url(cik, older)?
    } else {
        cik.submissions_url()
    };
    let response = provider_agent()
        .get(&url)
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
    let bytes = response_body_limited(response, MAX_BYTES as u64).map_err(|(_, detail)| {
        anyhow!("EDGAR could not be reached. {detail} You can import the official JSON file.")
    })?;
    save(
        db,
        Some(cik),
        older,
        &bytes,
        Origin::OfficialDownload,
        Utc::now(),
    )
}

fn save(
    db: &Path,
    cik: Option<Cik>,
    older: Option<&str>,
    bytes: &[u8],
    origin: Origin,
    received: DateTime<Utc>,
) -> Result<ResultView> {
    let (history, imported) = Store::open(db)?.update_filings(|history| {
        if let Some(older) = older {
            let cik = cik.ok_or_else(|| anyhow!("Choose the company for this older file."))?;
            Ok(history.import_older(cik, older, bytes, origin, received)?)
        } else {
            Ok(history.import_recent(bytes, cik, origin, received)?)
        }
    })?;
    let view = history.as_of(Some(imported.company), Utc::now().max(received));
    Ok(ResultView { imported, view })
}
