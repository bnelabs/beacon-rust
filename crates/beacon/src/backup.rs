use std::fs::{self, File};
use std::io::BufReader;
use std::path::Path;

use anyhow::{Context, Result, bail};
use beacon_core::backup::Archive;
use chrono::{DateTime, Utc};
use serde::Serialize;

use crate::export;
use crate::store::Store;

#[derive(Debug, Serialize)]
pub struct Summary {
    pub schema_version: u32,
    pub created_at: DateTime<Utc>,
    pub content_sha256: String,
    pub datasets: usize,
    pub monitoring_histories: usize,
    pub legacy_snapshots: usize,
    pub legacy_exposures: usize,
    pub legacy_jobs: usize,
    pub clearing_jobs: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scenario_jobs: Option<usize>,
    pub custom_sources: usize,
}

pub fn create(db: &Path, destination: &Path) -> Result<Summary> {
    let archive = Store::archive_existing(db)?;
    export::write_json(&archive, destination)?;
    Ok(summary(&archive))
}

pub fn verify(backup: &Path) -> Result<Summary> {
    Ok(summary(&open(backup)?))
}

pub fn restore(backup: &Path, destination: &Path) -> Result<Summary> {
    let archive = open(backup)?;
    if destination.symlink_metadata().is_ok() {
        bail!("Choose a new file for the restored workspace.");
    }
    let parent = destination
        .parent()
        .filter(|path| !path.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    fs::create_dir_all(parent)
        .with_context(|| format!("Create the restore folder {}", parent.display()))?;
    let staged = tempfile::NamedTempFile::new_in(parent)?;
    {
        let store = Store::open(staged.path())?;
        store.restore_empty(&archive.state)?;
    }
    staged.as_file().sync_all()?;
    staged.persist_noclobber(destination).with_context(|| {
        format!(
            "Publish the restored workspace at {}",
            destination.display()
        )
    })?;
    Ok(summary(&archive))
}

fn open(backup: &Path) -> Result<Archive> {
    let file = File::open(backup).with_context(|| format!("Open backup {}", backup.display()))?;
    let archive: Archive =
        serde_json::from_reader(BufReader::new(file)).context("Read workspace backup")?;
    archive.verify()?;
    Ok(archive)
}

fn summary(archive: &Archive) -> Summary {
    let scenario_jobs = archive
        .state
        .clearing_jobs
        .iter()
        .filter(|job| job.entry.scenario_method.is_some())
        .count();
    Summary {
        schema_version: archive.schema_version,
        created_at: archive.created_at,
        content_sha256: archive.content_sha256.clone(),
        datasets: archive.state.datasets.len(),
        monitoring_histories: archive.state.monitoring.len(),
        legacy_snapshots: archive.state.legacy.len(),
        legacy_exposures: archive.state.legacy_exposures.len(),
        legacy_jobs: archive.state.legacy_jobs.len(),
        clearing_jobs: archive.state.clearing_jobs.len() - scenario_jobs,
        scenario_jobs: (scenario_jobs != 0).then_some(scenario_jobs),
        custom_sources: archive.state.custom_sources.len(),
    }
}

#[cfg(test)]
mod tests {
    use beacon_core::backup::State;
    use beacon_core::monitoring::{Direction, Feed, MonitorHistory, Threshold};
    use beacon_core::{Dataset, EXAMPLE_AFTER, EXAMPLE_BEFORE, parse_cutoff};

    use super::*;

    #[test]
    fn backup_restores_historical_answers_and_refuses_corruption_or_overwrite() {
        let directory = tempfile::tempdir().unwrap();
        let original = directory.path().join("original.redb");
        let backup = directory.path().join("local.beacon-backup");
        let restored = directory.path().join("restored.redb");
        let feed = Feed::EcbEstr;
        let mut history = MonitorHistory::new(feed);
        history
            .set_threshold(Some(Threshold {
                direction: Direction::AtOrAbove,
                amount: 3.0,
            }))
            .unwrap();
        let dataset = Dataset::example().unwrap();
        let cutoffs = [EXAMPLE_BEFORE, EXAMPLE_AFTER].map(|date| parse_cutoff(date).unwrap());
        let certificates = cutoffs.map(|cutoff| dataset.as_of(cutoff).certify().unwrap());
        let source = Store::open(&original).unwrap();
        source
            .restore_empty(&State {
                datasets: vec![dataset],
                monitoring: vec![history],
                legacy: Vec::new(),
                legacy_exposures: Vec::new(),
                legacy_jobs: Vec::new(),
                clearing_jobs: Vec::new(),
                news: Default::default(),
                filings: Default::default(),
                bea: Default::default(),
                custom_sources: Vec::new(),
                bank_failures: Default::default(),
            })
            .unwrap();
        drop(source);

        let created = create(&original, &backup).unwrap();
        assert_eq!(created.datasets, 1);
        assert_eq!(created.monitoring_histories, 1);
        assert_eq!(
            verify(&backup).unwrap().content_sha256,
            created.content_sha256
        );
        assert_eq!(
            restore(&backup, &restored).unwrap().content_sha256,
            created.content_sha256
        );
        assert!(
            restore(&backup, &restored)
                .unwrap_err()
                .to_string()
                .contains("new file")
        );
        let store = Store::open(&restored).unwrap();
        assert_eq!(
            cutoffs.map(|cutoff| {
                store
                    .vintage("three-bank-example", cutoff)
                    .unwrap()
                    .certify()
                    .unwrap()
            }),
            certificates
        );
        let monitor = store.history(feed).unwrap().as_of(cutoffs[1]).unwrap();
        assert_eq!(monitor.threshold.unwrap().amount, 3.0);

        let mut damaged: serde_json::Value =
            serde_json::from_reader(File::open(&backup).unwrap()).unwrap();
        damaged["state"]["monitoring"][0]["threshold"]["amount"] = serde_json::json!(4.0);
        let damaged_path = directory.path().join("damaged.beacon-backup");
        fs::write(&damaged_path, serde_json::to_vec(&damaged).unwrap()).unwrap();
        let refused = directory.path().join("refused.redb");
        assert!(
            restore(&damaged_path, &refused)
                .unwrap_err()
                .to_string()
                .contains("digest")
        );
        assert!(!refused.exists());
    }
}
