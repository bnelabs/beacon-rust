use std::collections::{BTreeMap, BTreeSet, btree_map::Entry};
use std::fmt::Debug;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::ingest::{Batch, SourceHashes};
use crate::model::{DataKind, Manifest, NetworkEdition, Observation};
use crate::{Result, digest, invalid, valid_sha256};

pub const EXAMPLE_BEFORE: &str = "2025-01-06";
pub const EXAMPLE_AFTER: &str = "2025-01-09";
const POLICY: &str = "beacon-csv-v1";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Clock {
    Local,
    Simulated,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Receipt {
    pub first_seen_at: DateTime<Utc>,
    pub certified_at: DateTime<Utc>,
    pub clock: Clock,
    pub raw_files: SourceHashes,
}

impl Receipt {
    pub fn available(&self, cutoff: DateTime<Utc>, published: Option<DateTime<Utc>>) -> bool {
        self.first_seen_at <= cutoff && published.is_none_or(|time| time <= cutoff)
    }

    fn validate(&self, kind: DataKind) -> Result<()> {
        if self.certified_at < self.first_seen_at {
            return Err(invalid("Certification time precedes first-seen time."));
        }
        if self.clock == Clock::Simulated && kind != DataKind::Synthetic {
            return Err(invalid("Simulated timestamps require a synthetic dataset."));
        }
        for hash in [
            &self.raw_files.manifest_sha256,
            &self.raw_files.observations_sha256,
            &self.raw_files.exposures_sha256,
        ] {
            if !valid_sha256(hash) {
                return Err(invalid("Invalid SHA-256 in source evidence."));
            }
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Certified<T> {
    pub data: T,
    pub receipt: Receipt,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Dataset {
    manifest: Manifest,
    observations: Vec<Certified<Observation>>,
    networks: Vec<Certified<NetworkEdition>>,
}

#[derive(Debug, Serialize)]
pub struct ImportSummary {
    pub dataset_id: String,
    pub inserted_observations: usize,
    pub inserted_network_editions: usize,
    pub already_present: usize,
}

impl ImportSummary {
    pub fn inserted(&self) -> bool {
        self.inserted_observations > 0 || self.inserted_network_editions > 0
    }
}

impl Dataset {
    /// Assemble records from storage. Callers loading an archive must verify the archive.
    pub fn from_records(
        manifest: Manifest,
        observations: Vec<Certified<Observation>>,
        networks: Vec<Certified<NetworkEdition>>,
    ) -> Self {
        Self {
            manifest,
            observations,
            networks,
        }
    }

    pub fn manifest(&self) -> &Manifest {
        &self.manifest
    }

    pub fn observations(&self) -> &[Certified<Observation>] {
        &self.observations
    }

    pub fn network_editions(&self) -> &[Certified<NetworkEdition>] {
        &self.networks
    }

    pub(crate) fn validate_stored(&self) -> Result<()> {
        let mut manifest = self.manifest.clone();
        manifest.normalize()?;
        if manifest != self.manifest {
            return Err(invalid("The stored manifest is outside canonical order."));
        }
        let mut observations = BTreeSet::new();
        for row in &self.observations {
            row.data.validate(&manifest)?;
            row.receipt.validate(manifest.data_kind)?;
            if !observations.insert((row.data.key(), row.data.revision)) {
                return Err(invalid(
                    "The stored dataset repeats an observation vintage.",
                ));
            }
        }
        let mut editions = BTreeSet::new();
        for row in &self.networks {
            row.data.validate(&manifest.network)?;
            row.receipt.validate(manifest.data_kind)?;
            let mut canonical = row.data.clone();
            canonical.normalize();
            if canonical != row.data || !editions.insert(row.data.key()) {
                return Err(invalid(
                    "A stored network vintage repeats or is outside canonical order.",
                ));
            }
        }
        Ok(())
    }

    pub fn import(
        previous: Option<Self>,
        batch: Batch,
        first_seen_at: DateTime<Utc>,
        certified_at: DateTime<Utc>,
    ) -> Result<(Self, ImportSummary)> {
        Self::merge(previous, batch, first_seen_at, certified_at, Clock::Local)
    }

    fn merge(
        previous: Option<Self>,
        batch: Batch,
        first_seen_at: DateTime<Utc>,
        certified_at: DateTime<Utc>,
        clock: Clock,
    ) -> Result<(Self, ImportSummary)> {
        let Batch {
            manifest,
            observations,
            networks,
            sources,
        } = batch;
        let previous = previous.unwrap_or_else(|| Self {
            manifest: manifest.clone(),
            observations: Vec::new(),
            networks: Vec::new(),
        });
        if previous.manifest != manifest {
            return Err(invalid(
                "The manifest differs from the registered dataset. Use the same manifest or a new dataset ID.",
            ));
        }
        let receipt = Receipt {
            first_seen_at,
            certified_at,
            clock,
            raw_files: sources,
        };
        receipt.validate(manifest.data_kind)?;
        let received = observations.len() + networks.len();
        let (observations, inserted_observations) = merge_records(
            previous.observations,
            observations,
            &receipt,
            "observation",
            |row| {
                (
                    row.provider.clone(),
                    row.series_key.clone(),
                    row.period,
                    row.revision,
                )
            },
        )?;
        let (networks, inserted_network_editions) = merge_records(
            previous.networks,
            networks,
            &receipt,
            "network edition",
            NetworkEdition::key,
        )?;
        let summary = ImportSummary {
            dataset_id: manifest.dataset_id.clone(),
            inserted_observations,
            inserted_network_editions,
            already_present: received - inserted_observations - inserted_network_editions,
        };
        Ok((
            Self {
                manifest,
                observations,
                networks,
            },
            summary,
        ))
    }

    pub fn as_of(&self, cutoff: DateTime<Utc>) -> Vintage {
        let mut latest: BTreeMap<_, &Certified<Observation>> = BTreeMap::new();
        for observation in &self.observations {
            let row = &observation.data;
            if row.known_at(observation.receipt.first_seen_at, cutoff) {
                latest
                    .entry(row.key())
                    .and_modify(|selected| {
                        if row.revision > selected.data.revision {
                            *selected = observation;
                        }
                    })
                    .or_insert(observation);
            }
        }
        let network = self
            .networks
            .iter()
            .filter(|edition| {
                edition.data.period <= cutoff.date_naive()
                    && edition.receipt.available(cutoff, edition.data.published_at)
            })
            .max_by_key(|edition| edition.data.key())
            .cloned();
        Vintage {
            as_of: cutoff,
            manifest: self.manifest.clone(),
            observations: latest.into_values().cloned().collect(),
            network,
        }
    }

    pub fn example() -> Result<Self> {
        let mut early = Batch::parse(
            include_bytes!("../../../fixtures/three-bank/manifest.json"),
            include_bytes!("../../../fixtures/three-bank/observations.csv"),
            include_bytes!("../../../fixtures/three-bank/exposures.csv"),
        )?;
        let late = Batch {
            manifest: early.manifest.clone(),
            sources: early.sources.clone(),
            observations: early
                .observations
                .extract_if(.., |row| row.revision == 2)
                .collect(),
            networks: early
                .networks
                .extract_if(.., |row| row.revision == 2)
                .collect(),
        };
        let (early, _) = Self::merge(
            None,
            early,
            "2025-01-03T10:00:00Z".parse().expect("example date"),
            "2025-01-03T10:00:01Z".parse().expect("example date"),
            Clock::Simulated,
        )?;
        let (dataset, _) = Self::merge(
            Some(early),
            late,
            "2025-01-08T10:00:00Z".parse().expect("example date"),
            "2025-01-08T10:00:01Z".parse().expect("example date"),
            Clock::Simulated,
        )?;
        Ok(dataset)
    }
}

fn merge_records<T: PartialEq, K: Ord + Debug>(
    previous: Vec<Certified<T>>,
    incoming: Vec<T>,
    receipt: &Receipt,
    label: &str,
    key: impl Fn(&T) -> K,
) -> Result<(Vec<Certified<T>>, usize)> {
    let mut records: BTreeMap<_, _> = previous
        .into_iter()
        .map(|row| (key(&row.data), row))
        .collect();
    let previous_count = records.len();
    for data in incoming {
        match records.entry(key(&data)) {
            Entry::Vacant(entry) => {
                entry.insert(Certified {
                    data,
                    receipt: receipt.clone(),
                });
            }
            Entry::Occupied(entry) if entry.get().data != data => {
                return Err(invalid(format!(
                    "Conflicting {label} at {:?}. Declare a new revision to change its contents.",
                    entry.key()
                )));
            }
            Entry::Occupied(_) => {}
        }
    }
    let inserted = records.len() - previous_count;
    Ok((records.into_values().collect(), inserted))
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Vintage {
    pub as_of: DateTime<Utc>,
    pub manifest: Manifest,
    pub observations: Vec<Certified<Observation>>,
    pub network: Option<Certified<NetworkEdition>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Certificate {
    pub policy_version: String,
    pub input_digest: String,
    pub certified_at: Option<DateTime<Utc>>,
}

impl Vintage {
    pub fn certify(&self) -> Result<Certificate> {
        let mut manifest = self.manifest.clone();
        manifest.normalize()?;
        if manifest != self.manifest {
            return Err(invalid("Vintage manifest is outside canonical order."));
        }
        if self
            .observations
            .windows(2)
            .any(|rows| rows[0].data.key() >= rows[1].data.key())
        {
            return Err(invalid(
                "Vintage observations must have unique keys in canonical order.",
            ));
        }
        let mut certified_at = None;
        for observation in &self.observations {
            let row = &observation.data;
            row.validate(&manifest)?;
            self.validate_receipt(&observation.receipt, row.period, row.published_at)?;
            certified_at = certified_at.max(Some(observation.receipt.certified_at));
        }
        if let Some(edition) = &self.network {
            let row = &edition.data;
            row.validate(&manifest.network)?;
            let mut canonical = row.clone();
            canonical.normalize();
            if &canonical != row {
                return Err(invalid("Vintage network rows are outside canonical order."));
            }
            self.validate_receipt(&edition.receipt, row.period, row.published_at)?;
            certified_at = certified_at.max(Some(edition.receipt.certified_at));
        }
        Ok(Certificate {
            policy_version: POLICY.to_owned(),
            input_digest: digest(self)?,
            certified_at,
        })
    }

    fn validate_receipt(
        &self,
        receipt: &Receipt,
        period: chrono::NaiveDate,
        published: Option<DateTime<Utc>>,
    ) -> Result<()> {
        receipt.validate(self.manifest.data_kind)?;
        if period > self.as_of.date_naive() || !receipt.available(self.as_of, published) {
            return Err(invalid(
                "A vintage record was unavailable at the as-of cutoff.",
            ));
        }
        Ok(())
    }
}
