mod legacy_jobs;
mod queue;

use std::collections::BTreeSet;
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{Context, Result, bail};
use beacon_core::backup::{Archive, State};
use beacon_core::legacy::ImportedSnapshot;
use beacon_core::legacy::exposure::ImportedExposure;
use beacon_core::monitoring::{Feed, MonitorHistory};
use beacon_core::news::{self, History as NewsHistory};
use beacon_core::{Batch, Dataset, ImportSummary, Manifest};
use beacon_core::{bea, custom_source, failures, filings};
use chrono::{DateTime, Utc};
pub use legacy_jobs::Summary as ArchivedJobSummary;
pub(crate) use queue::Finish as JobFinish;
use redb::{
    Database, DatabaseError, ReadOnlyDatabase, ReadTransaction, ReadableDatabase, ReadableTable,
    TableDefinition, TableError,
};

const STORE_VERSION: u32 = 1;
const METADATA: TableDefinition<&str, u32> = TableDefinition::new("metadata");
const DATASETS: TableDefinition<&str, &str> = TableDefinition::new("catalogue_v1");
const VINTAGES: TableDefinition<&str, &[u8]> = TableDefinition::new("dataset_vintages_v1");
const MONITOR: TableDefinition<&str, &[u8]> = TableDefinition::new("monitoring_v1");
const CUSTOM_SOURCES: TableDefinition<&str, &[u8]> = TableDefinition::new("custom_sources_v1");
const NEWS: TableDefinition<&str, &[u8]> = TableDefinition::new("release_history_v1");
const FILINGS: TableDefinition<&str, &[u8]> = TableDefinition::new("sec_filings_v1");
const BEA: TableDefinition<&str, &[u8]> = TableDefinition::new("bea_vintages_v1");
const BEA_ARCHIVE: &str = "gdp_gdi";
const FAILURES: TableDefinition<&str, &[u8]> = TableDefinition::new("fdic_failures_v1");
const FAILURE_HISTORY: &str = "history";
const FILING_HISTORY: &str = "history";
const LEGACY: TableDefinition<&str, &[u8]> = TableDefinition::new("legacy_snapshots_v1");
type ExposureKey<'a> = (&'a str, i64, u32);
const LEGACY_EXPOSURES: TableDefinition<ExposureKey<'_>, &[u8]> =
    TableDefinition::new("legacy_exposures_v1");
const MIB: u64 = 1024 * 1024;

pub struct Store(Database);

impl Store {
    pub fn open(path: &Path) -> Result<Self> {
        if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
            fs::create_dir_all(parent).with_context(|| format!("Create {}", parent.display()))?;
        }
        let db = open_when_available(|| {
            Database::builder()
                .set_cache_size(16 * MIB as usize)
                .create(path)
        })
        .with_context(|| format!("Open dataset store at {}", path.display()))?;
        Self::prepare(db)
    }

    #[cfg(target_os = "macos")]
    pub fn open_existing(path: &Path) -> Result<Self> {
        let db = open_when_available(|| {
            Database::builder()
                .set_cache_size(16 * MIB as usize)
                .open(path)
        })
        .with_context(|| format!("Open workspace at {}", path.display()))?;
        require_workspace(&db)?;
        Self::prepare(db)
    }

    fn prepare(db: Database) -> Result<Self> {
        let txn = db.begin_write()?;
        {
            let mut metadata = txn.open_table(METADATA)?;
            let version = metadata.get("schema_version")?.map(|value| value.value());
            match version {
                None => {
                    metadata.insert("schema_version", STORE_VERSION)?;
                    txn.open_table(DATASETS)?;
                    txn.open_table(VINTAGES)?;
                }
                Some(STORE_VERSION) => {}
                Some(version) => bail!("Unsupported store schema version {version}."),
            }
        }
        txn.open_table(MONITOR)?;
        txn.open_table(CUSTOM_SOURCES)?;
        txn.open_table(NEWS)?;
        txn.open_table(FILINGS)?;
        txn.open_table(LEGACY)?;
        txn.open_table(LEGACY_EXPOSURES)?;
        legacy_jobs::prepare(&txn)?;
        queue::prepare(&txn)?;
        txn.commit()?;
        Ok(Self(db))
    }

    pub fn catalogue(&self) -> Result<Vec<(String, String)>> {
        read_catalogue(&self.0.begin_read()?)
    }

    pub(crate) fn readonly_catalogue(path: &Path) -> Result<Vec<(String, String)>> {
        let database = open_when_available(|| ReadOnlyDatabase::open(path))?;
        require_workspace(&database)?;
        read_catalogue(&database.begin_read()?)
    }

    pub fn archive_existing(path: &Path) -> Result<Archive> {
        let db = open_when_available(|| ReadOnlyDatabase::open(path))
            .with_context(|| format!("Read workspace at {}", path.display()))?;
        require_workspace(&db)?;
        let txn = db.begin_read()?;
        let datasets = txn
            .open_table(VINTAGES)?
            .iter()?
            .map(|entry| {
                let (key, payload) = entry?;
                let dataset: Dataset = serde_json::from_slice(payload.value())?;
                if dataset.manifest().dataset_id != key.value() {
                    bail!("A dataset disagrees with its stored ID.");
                }
                Ok(dataset)
            })
            .collect::<Result<Vec<_>>>()?;
        let catalogue = txn
            .open_table(DATASETS)?
            .iter()?
            .map(|entry| {
                let (key, title) = entry?;
                Ok((key.value().to_owned(), title.value().to_owned()))
            })
            .collect::<Result<Vec<_>>>()?;
        if !catalogue
            .iter()
            .map(|(key, title)| (key.as_str(), title.as_str()))
            .eq(datasets.iter().map(|dataset| {
                let manifest = dataset.manifest();
                (manifest.dataset_id.as_str(), manifest.title.as_str())
            }))
        {
            bail!("The workspace catalogue disagrees with its datasets.");
        }
        let monitoring = match txn.open_table(MONITOR) {
            Ok(table) => table
                .iter()?
                .map(|entry| {
                    let (key, payload) = entry?;
                    let history: MonitorHistory = serde_json::from_slice(payload.value())?;
                    if history.feed().contract().id != key.value() {
                        bail!("A monitoring history disagrees with its stored feed ID.");
                    }
                    Ok(history)
                })
                .collect::<Result<Vec<_>>>()?,
            Err(TableError::TableDoesNotExist(_)) => Vec::new(),
            Err(error) => return Err(error.into()),
        };
        let legacy_exposures = match txn.open_table(LEGACY_EXPOSURES) {
            Ok(table) => table
                .iter()?
                .map(|entry| {
                    let (key, bytes) = entry?;
                    decode_exposure(key.value(), bytes.value())
                })
                .collect::<Result<Vec<_>>>()?,
            Err(TableError::TableDoesNotExist(_)) => Vec::new(),
            Err(error) => return Err(error.into()),
        };
        Ok(Archive::new(
            State {
                datasets,
                monitoring,
                legacy: read_legacy_catalogue(&txn)?,
                legacy_exposures,
                legacy_jobs: legacy_jobs::archive_all(&txn)?,
                clearing_jobs: queue::archive_all(&txn)?,
                news: read_news(&txn)?,
                filings: read_filings(&txn)?,
                bea: read_bea(&txn)?,
                custom_sources: read_custom_sources(&txn)?,
                bank_failures: read_failures(&txn)?,
            },
            Utc::now(),
        )?)
    }

    pub(crate) fn restore_empty(&self, state: &State) -> Result<()> {
        let txn = self.0.begin_write()?;
        {
            let mut catalogue = txn.open_table(DATASETS)?;
            let mut datasets = txn.open_table(VINTAGES)?;
            let mut monitoring = txn.open_table(MONITOR)?;
            let mut custom = txn.open_table(CUSTOM_SOURCES)?;
            let mut news_table = txn.open_table(NEWS)?;
            let mut filings_table = txn.open_table(FILINGS)?;
            let mut bea_table = txn.open_table(BEA)?;
            let mut failures_table = txn.open_table(FAILURES)?;
            let mut legacy = txn.open_table(LEGACY)?;
            let mut legacy_exposures = txn.open_table(LEGACY_EXPOSURES)?;
            if catalogue.iter()?.next().is_some()
                || datasets.iter()?.next().is_some()
                || monitoring.iter()?.next().is_some()
                || custom.iter()?.next().is_some()
                || news_table.iter()?.next().is_some()
                || filings_table.iter()?.next().is_some()
                || bea_table.iter()?.next().is_some()
                || failures_table.iter()?.next().is_some()
                || legacy.iter()?.next().is_some()
                || legacy_exposures.iter()?.next().is_some()
            {
                bail!("Restore requires an empty workspace.");
            }
            for dataset in &state.datasets {
                let manifest = dataset.manifest();
                let encoded = serde_json::to_vec(dataset)?;
                catalogue.insert(manifest.dataset_id.as_str(), manifest.title.as_str())?;
                datasets.insert(manifest.dataset_id.as_str(), encoded.as_slice())?;
            }
            for history in &state.monitoring {
                let encoded = serde_json::to_vec(history)?;
                monitoring.insert(history.feed().contract().id, encoded.as_slice())?;
            }
            for history in &state.custom_sources {
                let encoded = serde_json::to_vec(history)?;
                custom.insert(history.source().id.as_str(), encoded.as_slice())?;
            }
            if !state.news.is_empty() {
                let encoded = serde_json::to_vec(&state.news)?;
                news_table.insert(news::FEED_ID, encoded.as_slice())?;
            }
            if !state.filings.is_empty() {
                let encoded = serde_json::to_vec(&state.filings)?;
                filings_table.insert(FILING_HISTORY, encoded.as_slice())?;
            }
            if !state.bea.is_empty() {
                let encoded = serde_json::to_vec(&state.bea)?;
                bea_table.insert(BEA_ARCHIVE, encoded.as_slice())?;
            }
            if !state.bank_failures.is_empty() {
                let encoded = serde_json::to_vec(&state.bank_failures)?;
                failures_table.insert(FAILURE_HISTORY, encoded.as_slice())?;
            }
            for snapshot in &state.legacy {
                let encoded = serde_json::to_vec(snapshot)?;
                legacy.insert(snapshot.snapshot.snapshot_id.as_str(), encoded.as_slice())?;
            }
            for exposure in &state.legacy_exposures {
                let encoded = serde_json::to_vec(exposure)?;
                legacy_exposures.insert(exposure_key(exposure), encoded.as_slice())?;
            }
        }
        legacy_jobs::restore(&txn, &state.legacy_jobs)?;
        queue::restore(&txn, &state.clearing_jobs)?;
        txn.commit()?;
        Ok(())
    }

    pub fn save_legacy(&self, snapshot: ImportedSnapshot) -> Result<(ImportedSnapshot, bool)> {
        snapshot.verify()?;
        let id = snapshot.snapshot.snapshot_id.as_str();
        let txn = self.0.begin_write()?;
        {
            let mut table = txn.open_table(LEGACY)?;
            let previous = table
                .get(id)?
                .map(|row| serde_json::from_slice::<ImportedSnapshot>(row.value()))
                .transpose()?;
            if let Some(previous) = previous {
                if previous.import_sha256 != snapshot.import_sha256 {
                    bail!("This legacy snapshot already has different import evidence.");
                }
                return Ok((previous, false));
            }
            let bytes = serde_json::to_vec(&snapshot)?;
            table.insert(id, bytes.as_slice())?;
        }
        txn.commit()?;
        Ok((snapshot, true))
    }

    pub fn legacy_snapshots(&self) -> Result<Vec<ImportedSnapshot>> {
        read_legacy_catalogue(&self.0.begin_read()?)
    }

    pub fn save_legacy_exposure(
        &self,
        exposure: ImportedExposure,
    ) -> Result<(ImportedExposure, bool)> {
        exposure.verify()?;
        let key = exposure_key(&exposure);
        let txn = self.0.begin_write()?;
        {
            let mut table = txn.open_table(LEGACY_EXPOSURES)?;
            if let Some(previous) = table.get(key)? {
                let previous = decode_exposure(key, previous.value())?;
                previous.verify()?;
                if previous.import_sha256 != exposure.import_sha256 {
                    bail!(
                        "This reporting institution and upload time already have different exposure evidence."
                    );
                }
                return Ok((previous, false));
            }
            let bytes = serde_json::to_vec(&exposure)?;
            table.insert(key, bytes.as_slice())?;
        }
        txn.commit()?;
        Ok((exposure, true))
    }

    pub fn legacy_exposure_sources(&self) -> Result<Vec<String>> {
        let txn = self.0.begin_read()?;
        let table = txn.open_table(LEGACY_EXPOSURES)?;
        let mut sources = BTreeSet::new();
        for row in table.iter()? {
            let (key, _) = row?;
            let (source, _, _) = key.value();
            if !sources.contains(source) {
                sources.insert(source.to_owned());
            }
        }
        Ok(sources.into_iter().collect())
    }

    pub fn legacy_exposure_as_of(
        &self,
        source: &str,
        cutoff: DateTime<Utc>,
    ) -> Result<Option<ImportedExposure>> {
        let txn = self.0.begin_read()?;
        let table = txn.open_table(LEGACY_EXPOSURES)?;
        let publication_span = (source, i64::MIN, 0)..=timestamp_key(source, cutoff);
        let Some(row) = table.range(publication_span)?.next_back() else {
            return Ok(None);
        };
        let (key, bytes) = row?;
        let exposure = decode_exposure(key.value(), bytes.value())?;
        exposure.verify()?;
        Ok(Some(exposure))
    }

    pub fn legacy_snapshot(&self, snapshot_id: &str) -> Result<ImportedSnapshot> {
        let txn = self.0.begin_read()?;
        let table = txn.open_table(LEGACY)?;
        let stored = table
            .get(snapshot_id)?
            .context("Unknown legacy snapshot.")?;
        let snapshot: ImportedSnapshot = serde_json::from_slice(stored.value())?;
        snapshot.verify()?;
        Ok(snapshot)
    }

    pub fn dataset(&self, name: &str) -> Result<Dataset> {
        read_dataset(&self.0.begin_read()?, name)
    }

    pub(crate) fn readonly_dataset(path: &Path, name: &str) -> Result<Dataset> {
        let database = open_when_available(|| ReadOnlyDatabase::open(path))?;
        require_workspace(&database)?;
        read_dataset(&database.begin_read()?, name)
    }

    pub fn history(&self, feed: Feed) -> Result<MonitorHistory> {
        read_monitor_history(&self.0.begin_read()?, feed)
    }

    pub(crate) fn custom_sources(&self) -> Result<Vec<custom_source::History>> {
        read_custom_sources(&self.0.begin_read()?)
    }

    pub(crate) fn custom_source(&self, id: &str) -> Result<custom_source::History> {
        read_custom_source(&self.0.begin_read()?, id)
    }

    pub(crate) fn readonly_custom_source(path: &Path, id: &str) -> Result<custom_source::History> {
        let database = Self::read_workspace(path)?;
        read_custom_source(&database.begin_read()?, id)
    }

    pub(crate) fn update_custom_source<T>(
        &self,
        id: &str,
        update: impl FnOnce(
            Option<custom_source::History>,
        ) -> Result<(Option<custom_source::History>, T)>,
    ) -> Result<T> {
        let txn = self.0.begin_write()?;
        let result = {
            let mut table = txn.open_table(CUSTOM_SOURCES)?;
            let saved = table
                .get(id)?
                .map(|entry| decode_custom_source(id, entry.value()))
                .transpose()?;
            let (next, result) = update(saved)?;
            if let Some(next) = next {
                anyhow::ensure!(
                    next.source().id == id,
                    "Source ID differs from the saved ID."
                );
                let encoded = serde_json::to_vec(&next)?;
                table.insert(id, encoded.as_slice())?;
            }
            result
        };
        txn.commit()?;
        Ok(result)
    }

    pub(crate) fn readonly_monitor_history(path: &Path, feed: Feed) -> Result<MonitorHistory> {
        let database = Self::read_workspace(path)?;
        read_monitor_history(&database.begin_read()?, feed)
    }

    pub(crate) fn read_workspace(path: &Path) -> Result<ReadOnlyDatabase> {
        let database = open_when_available(|| ReadOnlyDatabase::open(path))?;
        require_workspace(&database)?;
        Ok(database)
    }

    #[cfg(target_os = "macos")]
    pub(crate) fn readonly_monitor_histories(
        path: &Path,
        feeds: &[Feed],
    ) -> Result<Vec<MonitorHistory>> {
        let database = Self::read_workspace(path)?;
        let txn = database.begin_read()?;
        feeds
            .iter()
            .map(|&feed| read_monitor_history(&txn, feed))
            .collect()
    }

    pub(crate) fn news(&self) -> Result<NewsHistory> {
        read_news(&self.0.begin_read()?)
    }

    pub(crate) fn filings(&self) -> Result<filings::History> {
        read_filings(&self.0.begin_read()?)
    }

    pub(crate) fn readonly_failures(path: &Path) -> Result<failures::History> {
        let db = Self::read_workspace(path)?;
        read_failures(&db.begin_read()?)
    }

    pub(crate) fn accept_failures(
        &self,
        collection: failures::Collection,
    ) -> Result<(failures::History, bool)> {
        let txn = self.0.begin_write()?;
        let (history, changed) = {
            let mut table = txn.open_table(FAILURES)?;
            let mut history: failures::History = table
                .get(FAILURE_HISTORY)?
                .map(|stored| serde_json::from_slice(stored.value()))
                .transpose()?
                .unwrap_or_default();
            history.verify()?;
            let changed = history.accept(collection)?;
            if changed {
                let encoded = serde_json::to_vec(&history)?;
                table.insert(FAILURE_HISTORY, encoded.as_slice())?;
            }
            (history, changed)
        };
        txn.commit()?;
        Ok((history, changed))
    }

    pub(crate) fn update_filings(
        &self,
        update: impl FnOnce(&mut filings::History) -> Result<filings::Imported>,
    ) -> Result<(filings::History, filings::Imported)> {
        let txn = self.0.begin_write()?;
        let (history, imported) = {
            let mut table = txn.open_table(FILINGS)?;
            let mut history: filings::History = table
                .get(FILING_HISTORY)?
                .map(|saved| serde_json::from_slice(saved.value()))
                .transpose()?
                .unwrap_or_default();
            let imported = update(&mut history)?;
            let encoded = serde_json::to_vec(&history)?;
            table.insert(FILING_HISTORY, encoded.as_slice())?;
            (history, imported)
        };
        txn.commit()?;
        Ok((history, imported))
    }

    pub(crate) fn add_news(
        &self,
        headlines: Vec<news::Headline>,
        received: DateTime<Utc>,
    ) -> Result<usize> {
        let txn = self.0.begin_write()?;
        let added;
        {
            let mut table = txn.open_table(NEWS)?;
            let mut history: NewsHistory = table
                .get(news::FEED_ID)?
                .map(|stored| serde_json::from_slice(stored.value()))
                .transpose()?
                .unwrap_or_default();
            added = history.accept(headlines, received)?;
            let encoded = serde_json::to_vec(&history)?;
            table.insert(news::FEED_ID, encoded.as_slice())?;
        }
        txn.commit()?;
        Ok(added)
    }

    pub fn update_history<T>(
        &self,
        feed: Feed,
        update: impl FnOnce(&mut MonitorHistory) -> Result<T>,
    ) -> Result<T> {
        let txn = self.0.begin_write()?;
        let result;
        {
            let mut table = txn.open_table(MONITOR)?;
            let id = feed.contract().id;
            let mut history = table
                .get(id)?
                .map(|stored| serde_json::from_slice(stored.value()))
                .transpose()?
                .unwrap_or_else(|| MonitorHistory::new(feed));
            result = update(&mut history)?;
            let payload = serde_json::to_vec(&history)?;
            table.insert(id, payload.as_slice())?;
        }
        txn.commit()?;
        Ok(result)
    }

    pub fn import(&self, manifest: &Path) -> Result<ImportSummary> {
        let directory = manifest
            .parent()
            .context("Choose an input manifest file.")?;
        let manifest_bytes = read_bounded(manifest, MIB)?;
        let read_csv = |name: &str| match read_bounded(&directory.join(name), 16 * MIB) {
            Err(error)
                if error
                    .downcast_ref::<io::Error>()
                    .is_some_and(|cause| cause.kind() == io::ErrorKind::NotFound) =>
            {
                bail!("Put {name} next to manifest.json, then import again.");
            }
            result => result,
        };
        let observations = read_csv("observations.csv")?;
        let exposures = read_csv("exposures.csv")?;
        let first_seen = Utc::now();
        let batch = Batch::parse(&manifest_bytes, &observations, &exposures)?;
        let Manifest {
            dataset_id, title, ..
        } = batch.manifest();
        let dataset_id = dataset_id.clone();
        let title = title.clone();

        let txn = self.0.begin_write()?;
        let summary;
        {
            let mut vintages = txn.open_table(VINTAGES)?;
            let previous = vintages
                .get(dataset_id.as_str())?
                .map(|bytes| serde_json::from_slice(bytes.value()))
                .transpose()?;
            let certified_at = Utc::now().max(first_seen);
            let (dataset, imported) = Dataset::import(previous, batch, first_seen, certified_at)?;
            if imported.inserted() {
                let payload = serde_json::to_vec(&dataset)?;
                vintages.insert(dataset_id.as_str(), payload.as_slice())?;
                let mut catalogue = txn.open_table(DATASETS)?;
                catalogue.insert(dataset_id.as_str(), title.as_str())?;
            }
            summary = imported;
        }
        txn.commit()?;
        Ok(summary)
    }
}

fn require_workspace(db: &impl ReadableDatabase) -> Result<()> {
    let txn = db.begin_read()?;
    let metadata = txn
        .open_table(METADATA)
        .context("Read workspace metadata")?;
    let version = metadata.get("schema_version")?.map(|row| row.value());
    anyhow::ensure!(
        version == Some(STORE_VERSION),
        "Unsupported or missing workspace schema."
    );
    Ok(())
}

fn read_catalogue(txn: &ReadTransaction) -> Result<Vec<(String, String)>> {
    let table = txn.open_table(DATASETS)?;
    table
        .iter()?
        .map(|row| {
            let (id, title) = row?;
            Ok((id.value().to_owned(), title.value().to_owned()))
        })
        .collect()
}

fn read_custom_sources(txn: &ReadTransaction) -> Result<Vec<custom_source::History>> {
    let table = match txn.open_table(CUSTOM_SOURCES) {
        Ok(table) => table,
        Err(TableError::TableDoesNotExist(_)) => return Ok(Vec::new()),
        Err(error) => return Err(error.into()),
    };
    table
        .iter()?
        .map(|entry| {
            let (id, bytes) = entry?;
            decode_custom_source(id.value(), bytes.value())
        })
        .collect()
}

fn read_custom_source(txn: &ReadTransaction, id: &str) -> Result<custom_source::History> {
    let table = txn.open_table(CUSTOM_SOURCES)?;
    let entry = table.get(id)?.context("No saved source has that ID.")?;
    decode_custom_source(id, entry.value())
}

fn decode_custom_source(id: &str, bytes: &[u8]) -> Result<custom_source::History> {
    let history: custom_source::History = serde_json::from_slice(bytes)?;
    anyhow::ensure!(
        history.source().id == id,
        "Saved source ID disagrees with its record."
    );
    Ok(history)
}

fn read_news(txn: &ReadTransaction) -> Result<NewsHistory> {
    let table = match txn.open_table(NEWS) {
        Ok(table) => table,
        Err(TableError::TableDoesNotExist(_)) => return Ok(NewsHistory::default()),
        Err(error) => return Err(error.into()),
    };
    Ok(table
        .get(news::FEED_ID)?
        .map(|stored| serde_json::from_slice(stored.value()))
        .transpose()?
        .unwrap_or_default())
}

fn read_filings(txn: &ReadTransaction) -> Result<filings::History> {
    let table = match txn.open_table(FILINGS) {
        Ok(table) => table,
        Err(TableError::TableDoesNotExist(_)) => return Ok(filings::History::default()),
        Err(error) => return Err(error.into()),
    };
    Ok(table
        .get(FILING_HISTORY)?
        .map(|saved| serde_json::from_slice(saved.value()))
        .transpose()?
        .unwrap_or_default())
}

fn read_dataset(txn: &ReadTransaction, id: &str) -> Result<Dataset> {
    let table = txn.open_table(VINTAGES)?;
    let record = table
        .get(id)?
        .with_context(|| format!("Unknown dataset {id:?}."))?;
    Ok(serde_json::from_slice(record.value())?)
}

fn read_legacy_catalogue(txn: &ReadTransaction) -> Result<Vec<ImportedSnapshot>> {
    match txn.open_table(LEGACY) {
        Ok(table) => table
            .iter()?
            .map(|entry| {
                let (key, payload) = entry?;
                let snapshot: ImportedSnapshot = serde_json::from_slice(payload.value())?;
                if snapshot.snapshot.snapshot_id != key.value() {
                    bail!("An archived snapshot disagrees with its stored ID.");
                }
                Ok(snapshot)
            })
            .collect(),
        Err(TableError::TableDoesNotExist(_)) => Ok(Vec::new()),
        Err(error) => Err(error.into()),
    }
}

fn timestamp_key(source: &str, date: DateTime<Utc>) -> ExposureKey<'_> {
    (source, date.timestamp(), date.timestamp_subsec_nanos())
}

fn exposure_key(exposure: &ImportedExposure) -> ExposureKey<'_> {
    timestamp_key(
        &exposure.manifest.source_institution,
        exposure.manifest.uploaded_at,
    )
}

fn decode_exposure(key: ExposureKey<'_>, bytes: &[u8]) -> Result<ImportedExposure> {
    let exposure = serde_json::from_slice(bytes)?;
    if exposure_key(&exposure) != key {
        bail!("An archived exposure disagrees with its stored source or upload time.");
    }
    Ok(exposure)
}

pub fn default_path() -> Result<PathBuf> {
    let base = std::env::home_dir().context("Locate your home directory or pass --db.")?;
    Ok(base.join("Library/Application Support/BEACON/beacon.redb"))
}

fn open_when_available<T>(
    mut open: impl FnMut() -> std::result::Result<T, DatabaseError>,
) -> std::result::Result<T, DatabaseError> {
    for _ in 0..20 {
        match open() {
            Err(DatabaseError::DatabaseAlreadyOpen) => {
                std::thread::sleep(Duration::from_millis(15))
            }
            result => return result,
        }
    }
    open()
}

fn read_monitor_history(txn: &ReadTransaction, feed: Feed) -> Result<MonitorHistory> {
    let table = match txn.open_table(MONITOR) {
        Ok(table) => table,
        Err(TableError::TableDoesNotExist(_)) => return Ok(MonitorHistory::new(feed)),
        Err(error) => return Err(error.into()),
    };
    let history = table
        .get(feed.contract().id)?
        .map(|stored| serde_json::from_slice(stored.value()))
        .transpose()?;
    Ok(history.unwrap_or_else(|| MonitorHistory::new(feed)))
}

fn read_bea(txn: &ReadTransaction) -> Result<bea::Archive> {
    let table = match txn.open_table(BEA) {
        Ok(table) => table,
        Err(TableError::TableDoesNotExist(_)) => return Ok(bea::Archive::default()),
        Err(error) => return Err(error.into()),
    };
    let archive: bea::Archive = table
        .get(BEA_ARCHIVE)?
        .map(|stored| serde_json::from_slice(stored.value()))
        .transpose()?
        .unwrap_or_default();
    archive.verify()?;
    Ok(archive)
}

fn read_failures(txn: &ReadTransaction) -> Result<failures::History> {
    let table = match txn.open_table(FAILURES) {
        Ok(table) => table,
        Err(TableError::TableDoesNotExist(_)) => return Ok(failures::History::default()),
        Err(error) => return Err(error.into()),
    };
    let history: failures::History = table
        .get(FAILURE_HISTORY)?
        .map(|row| serde_json::from_slice(row.value()))
        .transpose()?
        .unwrap_or_default();
    history.verify()?;
    Ok(history)
}

pub fn read_bounded(path: &Path, max_bytes: u64) -> Result<Vec<u8>> {
    let file = File::open(path).with_context(|| format!("Open {}", path.display()))?;
    read_file_bounded(file, path, max_bytes)
}

pub(crate) fn read_file_bounded(file: File, path: &Path, max_bytes: u64) -> Result<Vec<u8>> {
    if !file.metadata()?.is_file() {
        bail!("Choose a regular file at {}.", path.display());
    }
    let mut bytes = Vec::new();
    file.take(max_bytes + 1)
        .read_to_end(&mut bytes)
        .with_context(|| format!("Read {}", path.display()))?;
    if bytes.len() as u64 > max_bytes {
        bail!(
            "{} exceeds the {} byte size limit.",
            path.display(),
            max_bytes
        );
    }
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use beacon_core::monitoring::{Freshness, Health, ProviderBatch, Refresh, Window};
    use beacon_core::parse_cutoff;

    use super::*;

    #[test]
    fn adding_monitoring_preserves_legacy_data_and_failed_refreshes_keep_the_cache() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("beacon.redb");
        let fixture =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/three-bank/manifest.json");
        let cutoff = parse_cutoff("2099-12-31").unwrap();

        let store = Store::open(&path).unwrap();
        store.import(&fixture).unwrap();
        let initial = store
            .dataset("three-bank-example")
            .unwrap()
            .as_of(cutoff)
            .certify()
            .unwrap();

        // A v1 workspace predating monitoring has no monitoring table.
        let transaction = store.0.begin_write().unwrap();
        transaction.delete_table(MONITOR).unwrap();
        transaction.commit().unwrap();
        drop(store);

        let archive = Store::archive_existing(&path).unwrap();
        assert_eq!(archive.state.datasets.len(), 1);
        assert!(archive.state.monitoring.is_empty());

        let store = Store::open(&path).unwrap();
        assert_eq!(
            store
                .dataset("three-bank-example")
                .unwrap()
                .as_of(cutoff)
                .certify()
                .unwrap(),
            initial
        );
        let feed = Feed::EcbEstr;
        let received = parse_cutoff("2025-01-08").unwrap();
        let window = Window {
            from: parse_cutoff("2025-01-01").unwrap().date_naive(),
            through: received.date_naive(),
        };
        let body = include_bytes!("../../../fixtures/monitoring/ecb-estr.csv");
        let batch = ProviderBatch::parse(feed, window, body, None).unwrap();
        store
            .update_history(feed, |history| {
                Ok(history.accept(batch, received, received, received)?)
            })
            .unwrap();
        drop(store);

        let failure = parse_cutoff("2025-01-09").unwrap();
        let store = Store::open(&path).unwrap();
        store
            .update_history(feed, |history| {
                Ok(history.record_failure(
                    Refresh {
                        started_at: failure,
                        finished_at: failure,
                        health: Health::Unavailable,
                        detail: "Synthetic provider outage.".to_string(),
                    },
                    Some(window),
                )?)
            })
            .unwrap();
        drop(store);

        let reopened = Store::open(&path).unwrap();
        let view = reopened.history(feed).unwrap().as_of(failure).unwrap();
        assert_eq!(view.observations.len(), 2);
        assert_eq!(view.observations[1].observation.value, Some(3.1));
        assert_eq!(view.latest_refresh.unwrap().health, Health::Unavailable);
        assert_eq!(view.provider_checks.len(), 2);
        assert_eq!(view.provider_checks[1].request_window, Some(window));
        assert!(view.provider_checks[1].receipt.is_none());
        let before_outage = reopened.history(feed).unwrap().as_of(received).unwrap();
        assert_eq!(
            before_outage.latest_refresh.unwrap().health,
            Health::Available
        );
        assert_eq!(before_outage.provider_checks.len(), 1);
        assert_eq!(view.freshness, Freshness::Fresh);
        assert!(view.input_digest.is_some());
    }
}
