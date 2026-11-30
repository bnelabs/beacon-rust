use anyhow::{Context, Result, ensure};
use beacon_core::legacy::jobs::{ArchivedJob, Status};
use chrono::{DateTime, Utc};
use redb::{
    ReadTransaction, ReadableDatabase, ReadableTable, ReadableTableMetadata, TableDefinition,
    TableError, WriteTransaction,
};
use serde::{Deserialize, Serialize};

use super::Store;

const CATALOGUE: TableDefinition<&str, &[u8]> = TableDefinition::new("legacy_job_catalogue_v1");
const JOBS: TableDefinition<&str, &[u8]> = TableDefinition::new("legacy_job_archives_v1");

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Summary {
    pub archive_id: String,
    pub import_sha256: String,
    pub instance: String,
    pub legacy_id: i64,
    pub job_type: String,
    pub status: Status,
    pub created_at: DateTime<Utc>,
    pub imported_at: DateTime<Utc>,
    pub artifacts: usize,
}

impl From<&ArchivedJob> for Summary {
    fn from(archive: &ArchivedJob) -> Self {
        Self {
            archive_id: archive.archive_id.clone(),
            import_sha256: archive.import_sha256.clone(),
            instance: archive.instance.clone(),
            legacy_id: archive.job.id,
            job_type: archive.job.job_type.clone(),
            status: archive.job.status,
            created_at: archive.job.created_at,
            imported_at: archive.imported_at,
            artifacts: archive.artifacts.len(),
        }
    }
}

pub(super) fn prepare(txn: &WriteTransaction) -> Result<()> {
    txn.open_table(CATALOGUE)?;
    txn.open_table(JOBS)?;
    Ok(())
}

pub(super) fn restore(txn: &WriteTransaction, archives: &[ArchivedJob]) -> Result<()> {
    let mut catalogue = txn.open_table(CATALOGUE)?;
    let mut jobs = txn.open_table(JOBS)?;
    ensure!(
        catalogue.is_empty()? && jobs.is_empty()?,
        "Restore requires an empty legacy job archive."
    );
    for archive in archives {
        let key = archive.archive_id.as_str();
        catalogue.insert(key, serde_json::to_vec(&Summary::from(archive))?.as_slice())?;
        jobs.insert(key, serde_json::to_vec(archive)?.as_slice())?;
    }
    Ok(())
}

pub(super) fn archive_all(txn: &ReadTransaction) -> Result<Vec<ArchivedJob>> {
    let summaries = catalogue(txn)?;
    let jobs = match txn.open_table(JOBS) {
        Ok(table) => table
            .iter()?
            .map(|entry| {
                let (key, value) = entry?;
                decode(key.value(), value.value())
            })
            .collect::<Result<Vec<_>>>()?,
        Err(TableError::TableDoesNotExist(_)) => Vec::new(),
        Err(error) => return Err(error.into()),
    };
    ensure!(
        jobs.iter().map(Summary::from).eq(summaries),
        "The legacy job catalogue disagrees with its archived records."
    );
    Ok(jobs)
}

impl Store {
    pub fn save_archived_job(&self, archive: &ArchivedJob) -> Result<(Summary, bool)> {
        let summary = Summary::from(archive);
        let key = archive.archive_id.as_str();
        let txn = self.0.begin_write()?;
        {
            let mut catalogue = txn.open_table(CATALOGUE)?;
            let mut jobs = txn.open_table(JOBS)?;
            if let Some(existing) = jobs.get(key)? {
                let existing = decode(key, existing.value())?;
                existing.verify()?;
                ensure!(
                    existing.import_sha256 == archive.import_sha256,
                    "This legacy instance and job ID already have different archive evidence."
                );
                return Ok((Summary::from(&existing), false));
            }
            catalogue.insert(key, serde_json::to_vec(&summary)?.as_slice())?;
            jobs.insert(key, serde_json::to_vec(archive)?.as_slice())?;
        }
        txn.commit()?;
        Ok((summary, true))
    }

    pub fn archived_jobs(&self) -> Result<Vec<Summary>> {
        let mut summaries = catalogue(&self.0.begin_read()?)?;
        summaries.sort_unstable_by(|a, b| {
            (b.created_at, b.legacy_id, &b.instance).cmp(&(a.created_at, a.legacy_id, &a.instance))
        });
        Ok(summaries)
    }

    pub fn archived_job(&self, id: &str) -> Result<ArchivedJob> {
        let txn = self.0.begin_read()?;
        let table = txn.open_table(JOBS)?;
        let bytes = table.get(id)?.context("Unknown legacy job archive.")?;
        let archive = decode(id, bytes.value())?;
        archive.verify()?;
        Ok(archive)
    }
}

fn catalogue(txn: &ReadTransaction) -> Result<Vec<Summary>> {
    match txn.open_table(CATALOGUE) {
        Ok(table) => table
            .iter()?
            .map(|entry| {
                let (id, content) = entry?;
                let summary: Summary = serde_json::from_slice(content.value())?;
                ensure!(
                    summary.archive_id == id.value(),
                    "An archived job has an inconsistent catalogue key."
                );
                Ok(summary)
            })
            .collect(),
        Err(TableError::TableDoesNotExist(_)) => Ok(Vec::new()),
        Err(error) => Err(error.into()),
    }
}

fn decode(id: &str, bytes: &[u8]) -> Result<ArchivedJob> {
    let archive: ArchivedJob = serde_json::from_slice(bytes)?;
    ensure!(
        archive.archive_id == id,
        "An archived job disagrees with its stored ID."
    );
    Ok(archive)
}
