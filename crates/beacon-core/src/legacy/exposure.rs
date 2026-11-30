use std::collections::{BTreeMap, BTreeSet};

use bytes::Bytes;
use chrono::{DateTime, Utc};
use parquet::file::reader::{FileReader, SerializedFileReader};
use parquet::record::Field;
use serde::{Deserialize, Serialize};

use super::{parquet_payload, timestamp, validate_filename};
use crate::ingest::normalized_float;
use crate::model::{validate_amount, validate_text};
use crate::{Liability, Orientation, Result, Unit, digest, invalid, sha256, valid_sha256};

const VERSION: u32 = 1;
const MAX_EDGES: usize = 500_000;
const MAX_INSTITUTIONS: usize = 2_000;
const BASE_COLUMNS: &[&str] = &["debtor", "creditor", "amount"];
const DATED_COLUMNS: &[&str] = &["debtor", "creditor", "amount", "as_of"];

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Export {
    pub schema_version: u32,
    manifest: Manifest,
    matrix: Matrix,
    unit: Option<Unit>,
    orientation: Orientation,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    schema_version: u32,
    // This legacy filename is retained as evidence. Only the outer matrix path can be read.
    matrix_file: String,
    pub source_institution: String,
    pub as_of: Option<DateTime<Utc>>,
    pub uploaded_at: DateTime<Utc>,
    pub format: Format,
    pub byte_size: usize,
    pub content_hash: String,
    pub n_rows: usize,
    pub n_edges: usize,
    pub n_institutions: usize,
    pub gross_notional: f64,
    pub duplicate_edges_aggregated: usize,
    pub duplicate_pairs: Vec<[String; 2]>,
    pub institutions: Vec<String>,
    columns: Vec<String>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Format {
    Csv,
    Parquet,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Matrix {
    filename: String,
    sha256: String,
    format: Format,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ImportedExposure {
    pub schema_version: u32,
    pub manifest: Manifest,
    pub unit: Option<Unit>,
    pub orientation: Orientation,
    pub matrix_sha256: String,
    pub matrix_bytes: usize,
    pub imported_at: DateTime<Utc>,
    pub import_sha256: String,
    pub liabilities: Vec<Liability>,
}

impl Export {
    pub fn from_matrix(
        manifest: Manifest,
        filename: String,
        format: Format,
        unit: Option<Unit>,
        payload: &[u8],
    ) -> Self {
        Self {
            schema_version: VERSION,
            manifest,
            matrix: Matrix {
                filename,
                sha256: sha256(payload),
                format,
            },
            unit,
            orientation: Orientation::DebtorToCreditor,
        }
    }

    pub fn import(
        self,
        imported_at: DateTime<Utc>,
        read: impl FnOnce(&str) -> Result<Vec<u8>>,
    ) -> Result<ImportedExposure> {
        if self.schema_version != VERSION {
            return Err(invalid("Unsupported legacy exposure export version."));
        }
        self.manifest.validate(imported_at)?;
        validate_filename(&self.matrix.filename)?;
        if !valid_sha256(&self.matrix.sha256) {
            return Err(invalid("The archived matrix needs a valid SHA-256 digest."));
        }
        let payload = read(&self.matrix.filename)?;
        if sha256(&payload) != self.matrix.sha256 {
            return Err(invalid(
                "The archived matrix bytes do not match their digest.",
            ));
        }
        let matrix_bytes = payload.len();
        let mut liabilities = match self.matrix.format {
            Format::Csv => read_csv(&self.manifest, &payload)?,
            Format::Parquet => read_parquet(&self.manifest, payload)?,
        };
        liabilities.sort_unstable_by(|a, b| a.key().cmp(&b.key()));
        let mut exposure = ImportedExposure {
            schema_version: VERSION,
            manifest: self.manifest,
            unit: self.unit,
            orientation: self.orientation,
            matrix_sha256: self.matrix.sha256,
            matrix_bytes,
            imported_at,
            import_sha256: String::new(),
            liabilities,
        };
        exposure.validate_matrix()?;
        exposure.import_sha256 = exposure.calculate_digest()?;
        Ok(exposure)
    }
}

impl Manifest {
    pub fn matrix_filename(&self) -> &str {
        &self.matrix_file
    }

    pub fn economic_at(&self) -> DateTime<Utc> {
        self.as_of.unwrap_or(self.uploaded_at)
    }

    fn columns(&self) -> &'static [&'static str] {
        if self.as_of.is_some() {
            DATED_COLUMNS
        } else {
            BASE_COLUMNS
        }
    }

    fn validate(&self, imported_at: DateTime<Utc>) -> Result<()> {
        validate_text("Reporting institution", &self.source_institution)?;
        validate_filename(&self.matrix_file)?;
        if self.schema_version != VERSION
            || self.source_institution.trim() != self.source_institution
            || self.source_institution.chars().count() > 128
            || self.uploaded_at < self.economic_at()
            || imported_at < self.uploaded_at
            || !self
                .content_hash
                .strip_prefix("sha256:")
                .is_some_and(valid_sha256)
            || self.byte_size == 0
            || !(1..=MAX_EDGES).contains(&self.n_edges)
            || self.n_rows > MAX_EDGES
            || self.n_rows.checked_sub(self.n_edges) != Some(self.duplicate_edges_aggregated)
            || self.duplicate_pairs.len() > self.duplicate_edges_aggregated.min(50)
            || (self.duplicate_edges_aggregated > 0 && self.duplicate_pairs.is_empty())
            || !(2..=MAX_INSTITUTIONS).contains(&self.n_institutions)
            || self.n_institutions != self.institutions.len()
            || !self
                .columns
                .iter()
                .map(String::as_str)
                .eq(self.columns().iter().copied())
        {
            return Err(invalid(
                "The legacy exposure manifest has inconsistent dates, hashes, columns or counts.",
            ));
        }
        validate_amount("Legacy gross notional", self.gross_notional)
    }
}

impl ImportedExposure {
    pub fn verify(&self) -> Result<()> {
        if self.schema_version != VERSION || self.import_sha256 != self.calculate_digest()? {
            return Err(invalid(
                "The stored exposure does not match its import evidence.",
            ));
        }
        self.manifest.validate(self.imported_at)?;
        self.validate_matrix()
    }

    fn calculate_digest(&self) -> Result<String> {
        digest(&(
            VERSION,
            &self.manifest,
            self.unit,
            self.orientation,
            &self.matrix_sha256,
            self.matrix_bytes,
            &self.liabilities,
        ))
    }

    fn validate_matrix(&self) -> Result<()> {
        if self.unit.is_some_and(|unit| !unit.is_currency())
            || self.matrix_bytes == 0
            || !valid_sha256(&self.matrix_sha256)
        {
            return Err(invalid(
                "An archived exposure unit must be a currency or undeclared, with valid matrix evidence.",
            ));
        }
        if self.liabilities.len() != self.manifest.n_edges
            || self
                .liabilities
                .windows(2)
                .any(|pair| pair[0].key() >= pair[1].key())
        {
            return Err(invalid(
                "The archived matrix must contain the declared number of distinct directed edges.",
            ));
        }
        let mut institutions = BTreeSet::new();
        let mut gross = 0.0;
        for edge in &self.liabilities {
            validate_amount("Archived exposure", edge.amount)?;
            if edge.debtor == edge.creditor {
                return Err(invalid(
                    "An archived exposure cannot point to its own debtor.",
                ));
            }
            for id in [&edge.debtor, &edge.creditor] {
                validate_text("Institution ID", id)?;
                if id.trim() != id || id.chars().count() > 128 {
                    return Err(invalid(
                        "An archived institution ID has invalid spacing or length.",
                    ));
                }
                institutions.insert(id.as_str());
            }
            gross += edge.amount;
        }
        let mut folded = BTreeMap::new();
        for id in &institutions {
            if folded.insert(id.to_lowercase(), id).is_some() {
                return Err(invalid(
                    "Archived institution IDs collide after case folding.",
                ));
            }
        }
        let declared = self.manifest.gross_notional;
        let tolerance = 8.0 * f64::EPSILON * (self.liabilities.len() as f64) * gross.max(declared);
        if !gross.is_finite()
            || (gross - declared).abs() > tolerance
            || !institutions
                .into_iter()
                .eq(self.manifest.institutions.iter().map(String::as_str))
            || self
                .manifest
                .duplicate_pairs
                .windows(2)
                .any(|pairs| pairs[0] >= pairs[1])
            || self
                .manifest
                .duplicate_pairs
                .iter()
                .any(|[debtor, creditor]| {
                    let pair = (debtor.as_str(), creditor.as_str());
                    self.liabilities
                        .binary_search_by(|edge| edge.key().cmp(&pair))
                        .is_err()
                })
        {
            return Err(invalid(
                "Archived exposure totals, institutions or duplicate pairs disagree with the manifest.",
            ));
        }
        Ok(())
    }
}

fn read_csv(manifest: &Manifest, payload: &[u8]) -> Result<Vec<Liability>> {
    let mut reader = csv::Reader::from_reader(payload);
    let csv_error = |error| invalid(format!("Read archived exposure CSV: {error}"));
    if !reader
        .headers()
        .map_err(csv_error)?
        .iter()
        .eq(manifest.columns().iter().copied())
    {
        return Err(invalid(
            "The exposure CSV columns do not match the legacy manifest.",
        ));
    }
    let mut edges = Vec::new();
    for row in reader.records() {
        let row = row.map_err(csv_error)?;
        if edges.len() == manifest.n_edges
            || row
                .get(3)
                .is_some_and(|date| timestamp(date).is_none_or(|date| Some(date) != manifest.as_of))
        {
            return Err(invalid(
                "The exposure CSV disagrees with the declared row count or economic date.",
            ));
        }
        let amount = row[2]
            .parse()
            .map_err(|_| invalid("Archived exposure amounts must be numeric."))?;
        edges.push(Liability {
            debtor: row[0].to_owned(),
            creditor: row[1].to_owned(),
            amount: normalized_float(amount),
        });
    }
    Ok(edges)
}

fn read_parquet(manifest: &Manifest, payload: Vec<u8>) -> Result<Vec<Liability>> {
    use parquet_payload as parquet;

    let file = SerializedFileReader::new(Bytes::from(payload)).map_err(parquet::parquet_error)?;
    let metadata = file.metadata().file_metadata();
    let fields = metadata.schema_descr().root_schema().get_fields();
    if usize::try_from(metadata.num_rows()).ok() != Some(manifest.n_edges)
        || !fields
            .iter()
            .map(|field| field.name())
            .eq(manifest.columns().iter().copied())
        || !parquet::text_field(&fields[0])
        || !parquet::text_field(&fields[1])
        || !parquet::number_field(&fields[2])
    {
        return Err(invalid(
            "The exposure Parquet schema or row count disagrees with the legacy manifest.",
        ));
    }
    let nanos = fields
        .get(3)
        .is_some_and(|field| parquet::nanos_timestamp(field));
    if fields
        .get(3)
        .is_some_and(|field| !parquet::period_field(field, nanos))
    {
        return Err(invalid(
            "The archived exposure Parquet date type is unsupported.",
        ));
    }
    let mut edges = Vec::new();
    for row in file.get_row_iter(None).map_err(parquet::parquet_error)? {
        let row = row.map_err(parquet::parquet_error)?;
        let columns: Vec<_> = row.get_column_iter().map(|(_, field)| field).collect();
        let [Field::Str(debtor), Field::Str(creditor), amount, date @ ..] = columns.as_slice()
        else {
            return Err(invalid(
                "The exposure Parquet row has an invalid institution ID.",
            ));
        };
        let date = match date {
            [] => None,
            [field] => Some(parquet::read_period(field, nanos).ok_or_else(|| {
                invalid("An archived exposure Parquet date is missing or invalid.")
            })?),
            _ => return Err(invalid("The exposure Parquet row has extra fields.")),
        };
        if edges.len() == manifest.n_edges || date != manifest.as_of {
            return Err(invalid(
                "The exposure Parquet disagrees with the declared row count or economic date.",
            ));
        }
        let amount = parquet::read_value(amount)
            .flatten()
            .ok_or_else(|| invalid("An archived exposure Parquet amount is missing or invalid."))?;
        edges.push(Liability {
            debtor: debtor.clone(),
            creditor: creditor.clone(),
            amount: normalized_float(amount),
        });
    }
    Ok(edges)
}
