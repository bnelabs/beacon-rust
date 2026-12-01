use std::collections::{BTreeMap, BTreeSet};

use chrono::{DateTime, NaiveDate, Utc};
use serde::{Deserialize, Serialize, de::DeserializeOwned};

use crate::model::{Endowment, Liability, Manifest, NetworkEdition, Observation};
use crate::{Result, invalid, sha256};

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SourceHashes {
    pub manifest_sha256: String,
    pub observations_sha256: String,
    pub exposures_sha256: String,
}

#[derive(Debug)]
pub struct Batch {
    pub(crate) manifest: Manifest,
    pub(crate) observations: Vec<Observation>,
    pub(crate) networks: Vec<NetworkEdition>,
    pub(crate) sources: SourceHashes,
}

impl Batch {
    pub fn parse(manifest: &[u8], observations: &[u8], exposures: &[u8]) -> Result<Self> {
        let sources = SourceHashes {
            manifest_sha256: sha256(manifest),
            observations_sha256: sha256(observations),
            exposures_sha256: sha256(exposures),
        };
        let mut manifest: Manifest = serde_json::from_slice(manifest)
            .map_err(|error| invalid(format!("manifest.json: {error}")))?;
        manifest.normalize()?;

        let observations = read_observations(observations, &manifest)?;
        let networks = read_exposures(exposures, &manifest)?;

        if observations.is_empty() && networks.is_empty() {
            return Err(invalid("The CSV files contain no data records."));
        }
        Ok(Self {
            manifest,
            observations,
            networks,
            sources,
        })
    }

    pub fn manifest(&self) -> &Manifest {
        &self.manifest
    }

    pub fn into_parts(
        self,
    ) -> (
        Manifest,
        Vec<Observation>,
        Vec<NetworkEdition>,
        SourceHashes,
    ) {
        (
            self.manifest,
            self.observations,
            self.networks,
            self.sources,
        )
    }
}

fn read_observations(bytes: &[u8], manifest: &Manifest) -> Result<Vec<Observation>> {
    let mut reader = csv_reader(
        "observations.csv",
        bytes,
        &[
            "provider",
            "series_key",
            "period",
            "revision",
            "published_at",
            "unit",
            "value",
        ],
    )?;
    let mut observations = Vec::<Observation>::new();
    for row in reader.deserialize::<Observation>() {
        let mut observation = csv_row("observations.csv", row)?;
        observation.validate(manifest)?;
        observation.value = observation.value.map(normalized_float);
        observations.push(observation);
    }
    observations.sort_unstable_by(|a, b| (a.key(), a.revision).cmp(&(b.key(), b.revision)));
    for pair in observations.windows(2) {
        let first = &pair[0];
        let observation = &pair[1];
        if (first.key(), first.revision) == (observation.key(), observation.revision) {
            return Err(invalid(format!(
                "Duplicate observation for {}/{} on {} revision {}.",
                observation.provider,
                observation.series_key,
                observation.period,
                observation.revision
            )));
        }
    }
    Ok(observations)
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum RowKind {
    Endowment,
    Liability,
}

#[derive(Deserialize)]
struct ExposureRow {
    kind: RowKind,
    period: NaiveDate,
    revision: u32,
    published_at: Option<DateTime<Utc>>,
    unit: String,
    debtor: String,
    creditor: String,
    institution: String,
    amount: f64,
}

fn read_exposures(bytes: &[u8], manifest: &Manifest) -> Result<Vec<NetworkEdition>> {
    let mut reader = csv_reader(
        "exposures.csv",
        bytes,
        &[
            "kind",
            "period",
            "revision",
            "published_at",
            "unit",
            "debtor",
            "creditor",
            "institution",
            "amount",
        ],
    )?;
    let mut editions = BTreeMap::new();
    for row in reader.deserialize::<ExposureRow>() {
        let row = csv_row("exposures.csv", row)?;
        if row.unit != manifest.network.unit.as_str() {
            return Err(invalid(format!(
                "Exposure unit {:?} does not match network unit {}.",
                row.unit, manifest.network.unit
            )));
        }
        let edition = editions
            .entry((row.period, row.revision))
            .or_insert_with(|| NetworkEdition {
                period: row.period,
                revision: row.revision,
                published_at: row.published_at,
                endowments: Vec::new(),
                liabilities: Vec::new(),
            });
        if edition.published_at != row.published_at {
            return Err(invalid(format!(
                "Network period {} revision {} must share one provider publication timestamp.",
                row.period, row.revision
            )));
        }
        let amount = normalized_float(row.amount);
        match row.kind {
            RowKind::Endowment
                if row.debtor.is_empty()
                    && row.creditor.is_empty()
                    && !row.institution.is_empty() =>
            {
                edition.endowments.push(Endowment {
                    institution: row.institution,
                    amount,
                });
            }
            RowKind::Liability
                if row.institution.is_empty()
                    && !row.debtor.is_empty()
                    && !row.creditor.is_empty() =>
            {
                edition.liabilities.push(Liability {
                    debtor: row.debtor,
                    creditor: row.creditor,
                    amount,
                });
            }
            _ => {
                return Err(invalid(
                    "Ambiguous exposure row. An endowment names only an institution. A liability names only a debtor and creditor.",
                ));
            }
        }
    }
    let mut editions: Vec<_> = editions.into_values().collect();
    for edition in &mut editions {
        edition.normalize();
        edition.validate(&manifest.network)?;
    }
    Ok(editions)
}

fn csv_reader<'a>(file: &str, bytes: &'a [u8], expected: &[&str]) -> Result<csv::Reader<&'a [u8]>> {
    let mut reader = csv::ReaderBuilder::new()
        .trim(csv::Trim::All)
        .from_reader(bytes);
    let headers = reader
        .headers()
        .map_err(|error| invalid(format!("{file}: {error}")))?;
    let actual: BTreeSet<_> = headers.iter().collect();
    let required: BTreeSet<_> = expected.iter().copied().collect();
    if actual != required || headers.len() != expected.len() {
        return Err(invalid(format!(
            "{file} requires exactly these columns: {}.",
            expected.join(", ")
        )));
    }
    Ok(reader)
}

fn csv_row<T: DeserializeOwned>(file: &str, row: std::result::Result<T, csv::Error>) -> Result<T> {
    row.map_err(|error| invalid(format!("{file}: {error}")))
}

pub(crate) fn normalized_float(value: f64) -> f64 {
    if value == 0.0 { 0.0 } else { value }
}
