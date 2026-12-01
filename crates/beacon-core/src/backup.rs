use std::collections::BTreeSet;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::legacy::jobs::ArchivedJob;
use crate::queue::Job;
use crate::{Dataset, Result, bea, custom_source, digest, failures, filings, invalid, news};
use crate::{
    legacy::ImportedSnapshot, legacy::exposure::ImportedExposure, monitoring::MonitorHistory,
};

const VERSION: u32 = 1;

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Archive {
    pub schema_version: u32,
    pub created_at: DateTime<Utc>,
    pub content_sha256: String,
    pub state: State,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct State {
    pub datasets: Vec<Dataset>,
    pub monitoring: Vec<MonitorHistory>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub legacy: Vec<ImportedSnapshot>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub legacy_exposures: Vec<ImportedExposure>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub legacy_jobs: Vec<ArchivedJob>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub clearing_jobs: Vec<Job>,
    #[serde(default, skip_serializing_if = "news::History::is_empty")]
    pub news: news::History,
    #[serde(default, skip_serializing_if = "filings::History::is_empty")]
    pub filings: filings::History,
    #[serde(default, skip_serializing_if = "bea::Archive::is_empty")]
    pub bea: bea::Archive,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub custom_sources: Vec<custom_source::History>,
    #[serde(default, skip_serializing_if = "failures::History::is_empty")]
    pub bank_failures: failures::History,
}

impl Archive {
    pub fn new(mut state: State, created_at: DateTime<Utc>) -> Result<Self> {
        state
            .datasets
            .sort_unstable_by(|a, b| a.manifest().dataset_id.cmp(&b.manifest().dataset_id));
        state
            .monitoring
            .sort_unstable_by_key(|history| history.feed().contract().id);
        state
            .legacy
            .sort_unstable_by(|a, b| a.snapshot.snapshot_id.cmp(&b.snapshot.snapshot_id));
        state.legacy_exposures.sort_unstable_by(|a, b| {
            (&a.manifest.source_institution, a.manifest.uploaded_at)
                .cmp(&(&b.manifest.source_institution, b.manifest.uploaded_at))
        });
        state
            .legacy_jobs
            .sort_unstable_by(|a, b| a.archive_id.cmp(&b.archive_id));
        state.clearing_jobs.sort_unstable_by_key(|job| job.entry.id);
        state
            .custom_sources
            .sort_unstable_by(|a, b| a.source().id.cmp(&b.source().id));
        state.validate()?;
        let content_sha256 = digest(&(VERSION, created_at, &state))?;
        Ok(Self {
            schema_version: VERSION,
            created_at,
            content_sha256,
            state,
        })
    }

    pub fn verify(&self) -> Result<()> {
        if self.schema_version != VERSION {
            return Err(invalid("Unsupported workspace backup version."));
        }
        if self.content_sha256 != digest(&(self.schema_version, self.created_at, &self.state))? {
            return Err(invalid(
                "The workspace backup digest does not match its contents.",
            ));
        }
        self.state.validate()
    }
}

impl State {
    fn validate(&self) -> Result<()> {
        let mut datasets = BTreeSet::new();
        for dataset in &self.datasets {
            if !datasets.insert(dataset.manifest().dataset_id.as_str()) {
                return Err(invalid("The backup repeats a dataset ID."));
            }
            dataset.validate_stored()?;
        }
        let mut feeds = BTreeSet::new();
        for history in &self.monitoring {
            if !feeds.insert(history.feed().contract().id) {
                return Err(invalid("The backup repeats a monitoring feed."));
            }
            history.validate_stored()?;
        }
        let mut snapshots = BTreeSet::new();
        for snapshot in &self.legacy {
            if !snapshots.insert(snapshot.snapshot.snapshot_id.as_str()) {
                return Err(invalid("The backup repeats a legacy snapshot ID."));
            }
            snapshot.verify()?;
        }
        let mut exposures = BTreeSet::new();
        for exposure in &self.legacy_exposures {
            let manifest = &exposure.manifest;
            if !exposures.insert((manifest.source_institution.as_str(), manifest.uploaded_at)) {
                return Err(invalid("The backup repeats a legacy exposure vintage."));
            }
            exposure.verify()?;
        }
        let mut jobs = BTreeSet::new();
        for job in &self.legacy_jobs {
            if !jobs.insert(job.archive_id.as_str()) {
                return Err(invalid("The backup repeats a legacy job archive ID."));
            }
            job.verify()?;
        }
        let mut entries = BTreeSet::new();
        let mut keys = BTreeSet::new();
        for job in &self.clearing_jobs {
            if !entries.insert(job.entry.id) || !keys.insert(&job.entry.idempotency_key) {
                return Err(invalid(
                    "The backup repeats a clearing job or idempotency key.",
                ));
            }
            job.verify()?;
        }
        for job in &self.clearing_jobs {
            if let Some(previous) = job.entry.retry_of
                && !entries.contains(&previous)
            {
                return Err(invalid(
                    "The backup lacks the original clearing job for a retry.",
                ));
            }
        }
        self.news.validate_stored()?;
        self.filings.validate_stored()?;
        self.bea.verify()?;
        self.bank_failures.verify()?;
        let mut sources = BTreeSet::new();
        for history in &self.custom_sources {
            if !sources.insert(history.source().id.as_str()) {
                return Err(invalid("The backup repeats a custom source ID."));
            }
            history.validate_stored()?;
        }
        Ok(())
    }
}
