use std::fs;
use std::path::Path;

use anyhow::{Context, Result, ensure};
use beacon_core::legacy::exposure::{self, ImportedExposure};
use beacon_core::legacy::{Export, ImportedSnapshot};
use chrono::{DateTime, Utc};
use serde::Serialize;

use crate::store::{Store, read_bounded};

#[derive(Debug, Serialize)]
pub struct Summary {
    pub snapshot_id: String,
    pub job_id: String,
    pub captured_at: DateTime<Utc>,
    pub imported_at: DateTime<Utc>,
    pub import_sha256: String,
    pub legacy_rows: usize,
    pub queryable_series: usize,
    pub tables_for_review: usize,
}

#[derive(Serialize)]
pub struct ImportSummary {
    pub inserted: bool,
    pub snapshot: Summary,
}

impl From<&ImportedSnapshot> for Summary {
    fn from(snapshot: &ImportedSnapshot) -> Self {
        Self {
            snapshot_id: snapshot.snapshot.snapshot_id.clone(),
            job_id: snapshot.snapshot.job_id.clone(),
            captured_at: snapshot.captured_at,
            imported_at: snapshot.imported_at,
            import_sha256: snapshot.import_sha256.clone(),
            legacy_rows: snapshot.snapshot.rows,
            queryable_series: snapshot
                .tables
                .iter()
                .filter(|table| table.series.is_some())
                .count(),
            tables_for_review: snapshot
                .tables
                .iter()
                .filter(|table| table.review.is_some())
                .count(),
        }
    }
}

pub fn import(db: &Path, path: &Path) -> Result<ImportSummary> {
    let directory = path.parent().context("Choose a legacy export manifest.")?;
    let export: Export = serde_json::from_slice(&read_bounded(path, 1024 * 1024)?)?;
    let snapshot = export.import(Utc::now(), |filename| read_payload(directory, filename))?;
    let store = Store::open(db)?;
    let (snapshot, inserted) = store.save_legacy(snapshot)?;
    Ok(ImportSummary {
        inserted,
        snapshot: Summary::from(&snapshot),
    })
}

pub fn import_exposure(db: &Path, path: &Path) -> Result<(ImportedExposure, bool)> {
    let directory = path.parent().context("Choose a legacy exposure export.")?;
    let export: exposure::Export = serde_json::from_slice(&read_bounded(path, 1024 * 1024)?)?;
    let exposure = export.import(Utc::now(), |filename| read_payload(directory, filename))?;
    Store::open(db)?.save_legacy_exposure(exposure)
}

fn read_payload(directory: &Path, filename: &str) -> beacon_core::Result<Vec<u8>> {
    let payload = directory.join(filename);
    let read = || -> Result<Vec<u8>> {
        ensure!(
            fs::symlink_metadata(&payload)?.is_file(),
            "Legacy payload {filename:?} must be a regular file in the export folder."
        );
        read_bounded(&payload, 64 * 1024 * 1024)
    };
    read().map_err(|error| beacon_core::Error::Invalid(error.to_string()))
}

pub fn list(db: &Path) -> Result<Vec<Summary>> {
    let store = Store::open(db)?;
    let mut snapshots: Vec<_> = store
        .legacy_snapshots()?
        .iter()
        .map(Summary::from)
        .collect();
    snapshots.sort_unstable_by(|a, b| {
        (b.captured_at, &b.snapshot_id).cmp(&(a.captured_at, &a.snapshot_id))
    });
    Ok(snapshots)
}
