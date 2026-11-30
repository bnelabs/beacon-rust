pub(crate) mod prepare;

use std::fs::File;
use std::path::Path;

use anyhow::{Context, Result};
use beacon_core::legacy::exposure::{self, ImportedExposure};
use beacon_core::legacy::jobs::{self, ArchivedJob};
use beacon_core::legacy::{Export, ImportedSnapshot};
use chrono::{DateTime, Utc};
use rustix::fs::{Mode, OFlags};
use serde::Serialize;

use crate::export;
use crate::store::{ArchivedJobSummary, Store, read_bounded, read_file_bounded};

const MAX_PAYLOAD: usize = 64 * 1024 * 1024;
const MAX_MANIFEST: usize = 1024 * 1024;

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
    let export: Export = serde_json::from_slice(&read_bounded(path, MAX_MANIFEST as u64)?)?;
    let snapshot = export.import(Utc::now(), |filename| {
        read_payload(directory, filename, MAX_PAYLOAD)
    })?;
    let store = Store::open(db)?;
    let (snapshot, inserted) = store.save_legacy(snapshot)?;
    Ok(ImportSummary {
        inserted,
        snapshot: Summary::from(&snapshot),
    })
}

pub fn import_exposure(db: &Path, path: &Path) -> Result<(ImportedExposure, bool)> {
    let directory = path.parent().context("Choose a legacy exposure export.")?;
    let export: exposure::Export =
        serde_json::from_slice(&read_bounded(path, MAX_MANIFEST as u64)?)?;
    let exposure = export.import(Utc::now(), |filename| {
        read_payload(directory, filename, MAX_PAYLOAD)
    })?;
    Store::open(db)?.save_legacy_exposure(exposure)
}

#[derive(Serialize)]
pub struct JobImport {
    pub inserted: bool,
    pub archive: ArchivedJobSummary,
}

pub fn import_job(db: &Path, path: &Path) -> Result<JobImport> {
    let directory = path.parent().context("Choose a legacy job export.")?;
    let export: jobs::Export = serde_json::from_slice(&read_bounded(path, MAX_MANIFEST as u64)?)?;
    let archive = export.import(Utc::now(), |filename, size| {
        read_payload(directory, filename, size)
    })?;
    let (archive, inserted) = Store::open(db)?.save_archived_job(&archive)?;
    Ok(JobImport { inserted, archive })
}

pub fn save_job_artifact(archive: &ArchivedJob, filename: &str, destination: &Path) -> Result<()> {
    let artifact = archive
        .artifacts
        .iter()
        .find(|artifact| artifact.spec.filename == filename)
        .context("Unknown archive attachment.")?;
    export::write_bytes(artifact.bytes(), destination)
}

fn read_payload(directory: &Path, filename: &str, limit: usize) -> beacon_core::Result<Vec<u8>> {
    read_regular_file(&directory.join(filename), limit)
        .map_err(|error| beacon_core::Error::Invalid(error.to_string()))
}

fn read_regular_file(path: &Path, limit: usize) -> Result<Vec<u8>> {
    let descriptor = rustix::fs::open(
        path,
        OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC,
        Mode::empty(),
    )
    .with_context(|| format!("Read the regular export file {}", path.display()))?;
    read_file_bounded(File::from(descriptor), path, limit as u64)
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
