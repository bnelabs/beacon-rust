use std::collections::{HashMap, hash_map::Entry};

use anyhow::{Context, Result, bail, ensure};
use beacon_core::{
    Batch, Certified, Clock, Dataset, ImportSummary, Manifest, NetworkEdition, Observation,
    Receipt, Vintage,
};
use chrono::{DateTime, Datelike, NaiveDate, Utc};
use redb::{
    ReadOnlyTable, ReadTransaction, ReadableTable, ReadableTableMetadata, Table, TableDefinition,
    TableError, WriteTransaction,
};

use super::DATASETS;

const OLD: TableDefinition<&str, &[u8]> = TableDefinition::new("dataset_vintages_v1");
type ManifestValue<'a> = (u64, &'a [u8]);
const MANIFESTS: TableDefinition<&str, ManifestValue<'_>> =
    TableDefinition::new("dataset_manifests_v2");

// The manifest orders the series by provider and series key. Dates are whole CE days.
type ObservationKey<'a> = (&'a str, u32, i32, u32);
type Timestamp = (i64, u32);
type ObservationValue = (u64, Option<Timestamp>, Option<u64>);
const OBSERVATIONS: TableDefinition<ObservationKey<'_>, ObservationValue> =
    TableDefinition::new("observation_vintages_v2");
type NetworkKey<'a> = (&'a str, i32, u32);
type NetworkValue<'a> = (u64, &'a [u8]);
const NETWORKS: TableDefinition<NetworkKey<'_>, NetworkValue<'_>> =
    TableDefinition::new("network_vintages_v2");
type ReceiptKey<'a> = (&'a str, u64);
const RECEIPTS: TableDefinition<ReceiptKey<'_>, &[u8]> =
    TableDefinition::new("dataset_receipts_v2");

pub(super) fn prepare(txn: &WriteTransaction) -> Result<()> {
    txn.open_table(OLD)?;
    txn.open_table(MANIFESTS)?;
    txn.open_table(OBSERVATIONS)?;
    txn.open_table(NETWORKS)?;
    txn.open_table(RECEIPTS)?;
    Ok(())
}

pub(super) fn import(
    txn: &WriteTransaction,
    batch: Batch,
    first_seen_at: DateTime<Utc>,
    certified_at: DateTime<Utc>,
) -> Result<ImportSummary> {
    let manifest = batch.manifest();
    let table = txn.open_table(MANIFESTS)?;
    let next = table
        .get(manifest.dataset_id.as_str())?
        .map(|entry| {
            let (last, stored) = entry.value();
            check_manifest(&serde_json::from_slice(stored)?, manifest)?;
            last.checked_add(1).context("Too many dataset receipts.")
        })
        .transpose()?;
    drop(table);
    if next.is_none() {
        let mut old = txn.open_table(OLD)?;
        let id = manifest.dataset_id.clone();
        let previous = old
            .get(id.as_str())?
            .map(|entry| decode_old(&id, entry.value()))
            .transpose()?;
        if let Some(previous) = previous {
            let (dataset, summary) =
                Dataset::import(Some(previous), batch, first_seen_at, certified_at)?;
            if summary.inserted() {
                drop(old.remove(id.as_str())?);
                write_full(txn, &dataset)?;
            }
            return Ok(summary);
        }
    }

    let (manifest, observations, networks, raw_files) = batch.into_parts();
    let id = manifest.dataset_id.as_str();
    let sequence = next.unwrap_or(1);
    let mut summary = ImportSummary {
        dataset_id: manifest.dataset_id.clone(),
        inserted_observations: 0,
        inserted_network_editions: 0,
        already_present: 0,
    };
    let mut saved_observations = txn.open_table(OBSERVATIONS)?;
    for observation in observations {
        let key = observation_key(&manifest, &observation)?;
        let value = observation_value(sequence, &observation);
        let previous = saved_observations.get(key)?.map(|entry| entry.value());
        if let Some((_, publication, amount)) = previous {
            ensure!(
                publication == value.1 && amount.map(f64::from_bits) == observation.value,
                "Conflicting observation at {:?} revision {}. Declare a new revision to change its contents.",
                observation.key(),
                observation.revision
            );
            summary.already_present += 1;
        } else {
            saved_observations.insert(key, value)?;
            summary.inserted_observations += 1;
        }
    }
    let mut saved_networks = txn.open_table(NETWORKS)?;
    for edition in networks {
        let key = network_key(id, &edition);
        let previous = saved_networks
            .get(key)?
            .map(|entry| decode_network(key, entry.value().1))
            .transpose()?;
        if let Some(prior) = previous {
            ensure!(
                prior == edition,
                "Conflicting network edition at {:?}. Declare a new revision to change its contents.",
                edition.key()
            );
            summary.already_present += 1;
        } else {
            let bytes = serde_json::to_vec(&edition)?;
            saved_networks.insert(key, (sequence, bytes.as_slice()))?;
            summary.inserted_network_editions += 1;
        }
    }
    if summary.inserted() {
        let receipt = Receipt {
            first_seen_at,
            certified_at,
            clock: Clock::Local,
            raw_files,
        };
        let bytes = serde_json::to_vec(&receipt)?;
        txn.open_table(RECEIPTS)?
            .insert((id, sequence), bytes.as_slice())?;
        save_manifest(txn, &manifest, sequence)?;
        txn.open_table(DATASETS)?
            .insert(id, manifest.title.as_str())?;
    }
    Ok(summary)
}

fn check_manifest(stored: &Manifest, incoming: &Manifest) -> Result<()> {
    ensure!(
        stored == incoming,
        "The manifest differs from the registered dataset. Use the same manifest or a new dataset ID."
    );
    Ok(())
}

fn save_manifest(txn: &WriteTransaction, manifest: &Manifest, sequence: u64) -> Result<()> {
    let encoded = serde_json::to_vec(manifest)?;
    txn.open_table(MANIFESTS)?
        .insert(manifest.dataset_id.as_str(), (sequence, encoded.as_slice()))?;
    Ok(())
}

pub(super) fn restore(txn: &WriteTransaction, datasets: &[Dataset]) -> Result<()> {
    ensure!(
        txn.open_table(OLD)?.is_empty()? && txn.open_table(MANIFESTS)?.is_empty()?,
        "Restore requires an empty workspace."
    );
    let mut catalogue = txn.open_table(DATASETS)?;
    for dataset in datasets {
        let manifest = dataset.manifest();
        let id = manifest.dataset_id.as_str();
        catalogue.insert(id, manifest.title.as_str())?;
        if canonical_record_order(dataset) {
            write_full(txn, dataset)?;
        } else {
            // Earlier portable backups accept records in any order. Preserve their export order.
            let bytes = serde_json::to_vec(dataset)?;
            txn.open_table(OLD)?.insert(id, bytes.as_slice())?;
        }
    }
    Ok(())
}

fn canonical_record_order(dataset: &Dataset) -> bool {
    dataset.observations().windows(2).all(|pair| {
        let (a, b) = (&pair[0].data, &pair[1].data);
        (a.key(), a.revision) < (b.key(), b.revision)
    }) && dataset
        .network_editions()
        .windows(2)
        .all(|pair| pair[0].data.key() < pair[1].data.key())
}

fn write_full(txn: &WriteTransaction, dataset: &Dataset) -> Result<()> {
    let manifest = dataset.manifest();
    let id = manifest.dataset_id.as_str();
    let mut receipts = txn.open_table(RECEIPTS)?;
    let mut sequences = HashMap::new();
    let mut observations = txn.open_table(OBSERVATIONS)?;
    for row in dataset.observations() {
        let sequence = receipt_sequence(&mut receipts, &mut sequences, id, &row.receipt)?;
        observations.insert(
            observation_key(manifest, &row.data)?,
            observation_value(sequence, &row.data),
        )?;
    }
    let mut networks = txn.open_table(NETWORKS)?;
    for edition in dataset.network_editions() {
        let sequence = receipt_sequence(&mut receipts, &mut sequences, id, &edition.receipt)?;
        let bytes = serde_json::to_vec(&edition.data)?;
        networks.insert(network_key(id, &edition.data), (sequence, bytes.as_slice()))?;
    }
    save_manifest(txn, manifest, sequences.len() as u64)
}

fn receipt_sequence<'a>(
    table: &mut Table<'_, ReceiptKey<'static>, &'static [u8]>,
    known: &mut HashMap<&'a Receipt, u64>,
    id: &str,
    receipt: &'a Receipt,
) -> Result<u64> {
    if let Some(sequence) = known.get(receipt) {
        return Ok(*sequence);
    }
    let sequence = known.len() as u64 + 1;
    let bytes = serde_json::to_vec(receipt)?;
    table.insert((id, sequence), bytes.as_slice())?;
    known.insert(receipt, sequence);
    Ok(sequence)
}

pub(super) fn as_of(txn: &ReadTransaction, id: &str, cutoff: DateTime<Utc>) -> Result<Vintage> {
    if let Some(index) = Index::open(txn)?
        && let Some(manifest) = index.manifest(id)?
    {
        return index.as_of(manifest, cutoff);
    }
    let old = txn.open_table(OLD)?;
    let entry = old
        .get(id)?
        .with_context(|| format!("Unknown dataset {id:?}."))?;
    Ok(decode_old(id, entry.value())?.as_of(cutoff))
}

pub(super) fn archive(
    txn: &ReadTransaction,
    catalogue: &[(String, String)],
) -> Result<Vec<Dataset>> {
    let old = txn.open_table(OLD)?;
    let index = Index::open(txn)?;
    let indexed_count = index
        .as_ref()
        .map_or(Ok(0), |index| index.manifests.len())?;
    ensure!(
        indexed_count + old.len()? == catalogue.len() as u64,
        "The workspace catalogue disagrees with its datasets."
    );
    catalogue
        .iter()
        .map(|(id, title)| {
            let legacy = old.get(id.as_str())?;
            let indexed = index
                .as_ref()
                .map(|index| index.manifest(id))
                .transpose()?
                .flatten();
            let dataset = match (indexed, legacy) {
                (Some(manifest), None) => {
                    index.as_ref().expect("indexed manifest").whole(manifest)?
                }
                (None, Some(entry)) => decode_old(id, entry.value())?,
                _ => bail!("The workspace catalogue disagrees with its datasets."),
            };
            ensure!(
                dataset.manifest().title == *title,
                "The workspace catalogue disagrees with its datasets."
            );
            Ok(dataset)
        })
        .collect()
}

fn decode_old(id: &str, bytes: &[u8]) -> Result<Dataset> {
    let dataset: Dataset = serde_json::from_slice(bytes)?;
    ensure!(
        dataset.manifest().dataset_id == id,
        "A dataset disagrees with its stored ID."
    );
    Ok(dataset)
}

struct Index {
    manifests: ReadOnlyTable<&'static str, ManifestValue<'static>>,
    observations: ReadOnlyTable<ObservationKey<'static>, ObservationValue>,
    networks: ReadOnlyTable<NetworkKey<'static>, NetworkValue<'static>>,
    receipts: ReadOnlyTable<ReceiptKey<'static>, &'static [u8]>,
}

impl Index {
    fn open(txn: &ReadTransaction) -> Result<Option<Self>> {
        let manifests = match txn.open_table(MANIFESTS) {
            Ok(table) => table,
            Err(TableError::TableDoesNotExist(_)) => return Ok(None),
            Err(error) => return Err(error.into()),
        };
        Ok(Some(Self {
            manifests,
            observations: txn.open_table(OBSERVATIONS)?,
            networks: txn.open_table(NETWORKS)?,
            receipts: txn.open_table(RECEIPTS)?,
        }))
    }

    fn manifest(&self, id: &str) -> Result<Option<Manifest>> {
        self.manifests
            .get(id)?
            .map(|entry| {
                let manifest: Manifest = serde_json::from_slice(entry.value().1)?;
                ensure!(
                    manifest.dataset_id == id,
                    "A dataset disagrees with its stored ID."
                );
                Ok(manifest)
            })
            .transpose()
    }

    fn receipt<'a>(
        &self,
        cache: &'a mut HashMap<u64, Receipt>,
        id: &str,
        sequence: u64,
    ) -> Result<&'a Receipt> {
        match cache.entry(sequence) {
            Entry::Occupied(entry) => Ok(entry.into_mut()),
            Entry::Vacant(entry) => {
                let stored = self
                    .receipts
                    .get((id, sequence))?
                    .context("A dataset record has no stored receipt.")?;
                Ok(entry.insert(serde_json::from_slice(stored.value())?))
            }
        }
    }

    fn as_of(&self, manifest: Manifest, cutoff: DateTime<Utc>) -> Result<Vintage> {
        let id = manifest.dataset_id.as_str();
        let latest_day = cutoff.date_naive().num_days_from_ce();
        let mut receipts = HashMap::new();
        let mut observations = Vec::new();
        for index in 0..manifest.series.len() {
            let series = u32::try_from(index)?;
            let mut selected_day = None;
            let start = observations.len();
            let keys = (id, series, i32::MIN, 0)..=(id, series, latest_day, u32::MAX);
            for entry in self.observations.range(keys)?.rev() {
                let (key, value) = entry?;
                let (_, _, day, _) = key.value();
                if selected_day == Some(day) {
                    continue;
                }
                let (sequence, time, _) = value.value();
                let receipt = self.receipt(&mut receipts, id, sequence)?;
                if receipt.available(cutoff, publication(time)?) {
                    observations.push(Certified {
                        data: decode_observation(&manifest, key.value(), value.value())?,
                        receipt: receipt.clone(),
                    });
                    selected_day = Some(day);
                }
            }
            observations[start..].reverse();
        }
        let mut network = None;
        for entry in self
            .networks
            .range((id, i32::MIN, 0)..=(id, latest_day, u32::MAX))?
            .rev()
        {
            let (key, value) = entry?;
            let (sequence, bytes) = value.value();
            let receipt = self.receipt(&mut receipts, id, sequence)?;
            if receipt.first_seen_at > cutoff {
                continue;
            }
            let edition = decode_network(key.value(), bytes)?;
            if receipt.available(cutoff, edition.published_at) {
                network = Some(Certified {
                    data: edition,
                    receipt: receipt.clone(),
                });
                break;
            }
        }
        Ok(Vintage {
            as_of: cutoff,
            manifest,
            observations,
            network,
        })
    }

    fn whole(&self, manifest: Manifest) -> Result<Dataset> {
        let id = manifest.dataset_id.as_str();
        let mut receipts = HashMap::new();
        let observations = self
            .observations
            .range((id, 0, i32::MIN, 0)..=(id, u32::MAX, i32::MAX, u32::MAX))?
            .map(|entry| {
                let (key, value) = entry?;
                Ok(Certified {
                    data: decode_observation(&manifest, key.value(), value.value())?,
                    receipt: self.receipt(&mut receipts, id, value.value().0)?.clone(),
                })
            })
            .collect::<Result<_>>()?;
        let networks = self
            .networks
            .range((id, i32::MIN, 0)..=(id, i32::MAX, u32::MAX))?
            .map(|entry| {
                let (key, value) = entry?;
                let (sequence, bytes) = value.value();
                Ok(Certified {
                    data: decode_network(key.value(), bytes)?,
                    receipt: self.receipt(&mut receipts, id, sequence)?.clone(),
                })
            })
            .collect::<Result<_>>()?;
        Ok(Dataset::from_records(manifest, observations, networks))
    }
}

fn observation_key<'a>(manifest: &'a Manifest, row: &Observation) -> Result<ObservationKey<'a>> {
    let (provider, series_key, period) = row.key();
    let series = manifest
        .series
        .binary_search_by(|series| {
            (series.provider.as_str(), series.series_key.as_str()).cmp(&(provider, series_key))
        })
        .ok()
        .context("A dataset record has no declared series.")?;
    Ok((
        &manifest.dataset_id,
        u32::try_from(series)?,
        period.num_days_from_ce(),
        row.revision,
    ))
}

fn observation_value(sequence: u64, row: &Observation) -> ObservationValue {
    (
        sequence,
        row.published_at
            .map(|date| (date.timestamp(), date.timestamp_subsec_nanos())),
        row.value.map(f64::to_bits),
    )
}

fn publication(stored: Option<Timestamp>) -> Result<Option<DateTime<Utc>>> {
    stored
        .map(|(seconds, nanoseconds)| {
            DateTime::from_timestamp(seconds, nanoseconds)
                .context("Invalid stored publication time.")
        })
        .transpose()
}

fn decode_observation(
    manifest: &Manifest,
    (_, series, day, revision): ObservationKey<'_>,
    (_, published, value): ObservationValue,
) -> Result<Observation> {
    let series = manifest
        .series
        .get(series as usize)
        .context("Invalid stored series index.")?;
    Ok(Observation {
        provider: series.provider.clone(),
        series_key: series.series_key.clone(),
        period: NaiveDate::from_num_days_from_ce_opt(day)
            .context("Invalid stored observation date.")?,
        revision,
        published_at: publication(published)?,
        unit: series.unit,
        value: value.map(f64::from_bits),
    })
}

fn network_key<'a>(id: &'a str, edition: &NetworkEdition) -> NetworkKey<'a> {
    (id, edition.period.num_days_from_ce(), edition.revision)
}

fn decode_network(key: NetworkKey<'_>, bytes: &[u8]) -> Result<NetworkEdition> {
    let edition = serde_json::from_slice(bytes)?;
    ensure!(
        network_key(key.0, &edition) == key,
        "A network edition disagrees with its stored key."
    );
    Ok(edition)
}
