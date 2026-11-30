use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use beacon_core::{Batch, Dataset, ImportSummary, Manifest};
use chrono::Utc;
use redb::{Database, ReadableDatabase, ReadableTable, TableDefinition};

const STORE_VERSION: u32 = 1;
const METADATA: TableDefinition<&str, u32> = TableDefinition::new("metadata");
const DATASETS: TableDefinition<&str, &str> = TableDefinition::new("catalogue_v1");
const VINTAGES: TableDefinition<&str, &[u8]> = TableDefinition::new("dataset_vintages_v1");
const MIB: u64 = 1024 * 1024;

pub struct Store(Database);

impl Store {
    pub fn open(path: &Path) -> Result<Self> {
        if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
            fs::create_dir_all(parent).with_context(|| format!("Create {}", parent.display()))?;
        }
        let db = Database::builder()
            .set_cache_size(16 * MIB as usize)
            .create(path)
            .with_context(|| format!("Open dataset store at {}", path.display()))?;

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
        txn.commit()?;
        Ok(Self(db))
    }

    pub fn catalogue(&self) -> Result<Vec<(String, String)>> {
        let txn = self.0.begin_read()?;
        let table = txn.open_table(DATASETS)?;
        table
            .iter()?
            .map(|row| {
                let (id, title) = row?;
                Ok((id.value().to_owned(), title.value().to_owned()))
            })
            .collect()
    }

    pub fn dataset(&self, name: &str) -> Result<Dataset> {
        let txn = self.0.begin_read()?;
        let table = txn.open_table(VINTAGES)?;
        let record = table
            .get(name)?
            .with_context(|| format!("Unknown dataset {name:?}."))?;
        Ok(serde_json::from_slice(record.value())?)
    }

    pub fn import(&self, manifest: &Path) -> Result<ImportSummary> {
        let directory = manifest
            .parent()
            .context("Choose an input manifest file.")?;
        let manifest_bytes = read_bounded(manifest, MIB)?;
        let observations = read_bounded(&directory.join("observations.csv"), 16 * MIB)?;
        let exposures = read_bounded(&directory.join("exposures.csv"), 16 * MIB)?;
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

pub fn default_path() -> Result<PathBuf> {
    let base = std::env::home_dir().context("Locate your home directory or pass --db.")?;
    Ok(base.join("Library/Application Support/BEACON/beacon.redb"))
}

pub fn read_bounded(path: &Path, max_bytes: u64) -> Result<Vec<u8>> {
    let file = File::open(path).with_context(|| format!("Open {}", path.display()))?;
    if !file.metadata()?.is_file() {
        bail!("Choose a regular file at {}.", path.display());
    }
    let mut bytes = Vec::new();
    file.take(max_bytes + 1)
        .read_to_end(&mut bytes)
        .with_context(|| format!("Read {}", path.display()))?;
    if bytes.len() as u64 > max_bytes {
        bail!(
            "{} exceeds the {} MiB size limit.",
            path.display(),
            max_bytes / MIB
        );
    }
    Ok(bytes)
}
