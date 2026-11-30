pub mod exposure;
pub mod jobs;
mod parquet_payload;
pub mod prepare;

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write;

use chrono::{DateTime, NaiveDate, NaiveDateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::model::{Cadence, validate_text};
use crate::{Result, Unit, digest, invalid, sha256, valid_sha256};

const VERSION: u32 = 1;

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Export {
    pub schema_version: u32,
    snapshot: serde_json::Value,
    files: Vec<FileSpec>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Snapshot {
    pub snapshot_id: String,
    pub job_id: String,
    pub created_at: String,
    pub rows: usize,
    pub columns: usize,
    pub datasets: Vec<Fingerprint>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Fingerprint {
    pub code: String,
    pub rows: usize,
    pub columns: usize,
    pub column_names: Vec<String>,
    pub content_hash: String,
    pub first_date: Option<String>,
    pub last_date: Option<String>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FileSpec {
    code: String,
    filename: String,
    sha256: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    csv: Option<CsvSpec>,
    #[serde(skip_serializing_if = "Option::is_none")]
    parquet: Option<ParquetSpec>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct CsvSpec {
    index_columns: usize,
    mapping: Option<Mapping>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ParquetSpec {
    index_columns: Vec<String>,
    mapping: Option<Mapping>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Mapping {
    pub provider: String,
    pub series_key: String,
    pub unit: Unit,
    pub cadence: Cadence,
    pub source: String,
    pub terms: String,
    pub period_column: String,
    pub value_column: String,
    pub entity_columns: Vec<String>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ImportedSnapshot {
    pub schema_version: u32,
    pub snapshot: Snapshot,
    pub captured_at: DateTime<Utc>,
    pub imported_at: DateTime<Utc>,
    pub import_sha256: String,
    pub tables: Vec<ImportedTable>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ImportedTable {
    pub code: String,
    pub file_sha256: String,
    pub file_bytes: usize,
    pub rows_verified: Option<usize>,
    pub series: Option<Series>,
    pub review: Option<String>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Series {
    pub mapping: Mapping,
    pub rows: Vec<Row>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Row {
    pub period: DateTime<Utc>,
    pub entities: Vec<String>,
    pub value: Option<f64>,
}

impl Export {
    pub fn from_snapshot(snapshot: Snapshot, files: Vec<FileSpec>) -> Result<Self> {
        Ok(Self {
            schema_version: VERSION,
            snapshot: serde_json::to_value(snapshot)?,
            files,
        })
    }

    pub fn import(
        self,
        imported_at: DateTime<Utc>,
        mut read: impl FnMut(&str) -> Result<Vec<u8>>,
    ) -> Result<ImportedSnapshot> {
        let Self {
            schema_version,
            mut snapshot,
            files,
        } = self;
        if schema_version != VERSION {
            return Err(invalid("Unsupported legacy export schema version."));
        }
        let fields = snapshot
            .as_object_mut()
            .ok_or_else(|| invalid("The legacy snapshot must be an object."))?;
        // Paths are meaningful only in the legacy environment. Files are bound by the outer export.
        for field in ["root", "files", "payload_bytes"] {
            fields.remove(field);
        }
        let mut snapshot: Snapshot = serde_json::from_value(snapshot)?;
        snapshot
            .datasets
            .sort_unstable_by(|a, b| a.code.cmp(&b.code));
        let captured_at = snapshot.verify()?;
        if captured_at > imported_at {
            return Err(invalid(
                "The legacy capture time is later than this import.",
            ));
        }

        let mut declarations = BTreeMap::new();
        let mut names = BTreeSet::new();
        for spec in files {
            validate_filename(&spec.filename)?;
            if !valid_sha256(&spec.sha256) || !names.insert(spec.filename.clone()) {
                return Err(invalid(
                    "Legacy files need unique filenames and valid SHA-256 digests.",
                ));
            }
            if declarations.insert(spec.code.clone(), spec).is_some() {
                return Err(invalid(
                    "A legacy dataset code has multiple payload declarations.",
                ));
            }
        }
        let mut tables = Vec::with_capacity(snapshot.datasets.len());
        let mut series_ids = BTreeSet::new();
        for fingerprint in &snapshot.datasets {
            let spec = declarations.remove(&fingerprint.code).ok_or_else(|| {
                invalid(format!(
                    "Missing payload for legacy dataset {:?}.",
                    fingerprint.code
                ))
            })?;
            let payload = read(&spec.filename)?;
            if sha256(&payload) != spec.sha256 {
                return Err(invalid(format!(
                    "The SHA-256 for {:?} does not match its legacy payload.",
                    spec.filename
                )));
            }
            let file_bytes = payload.len();
            let (rows_verified, series, review) = match (spec.csv, spec.parquet) {
                (Some(csv), None) => parse_csv(fingerprint, csv, &payload)?,
                (None, Some(parquet)) => parquet_payload::parse(fingerprint, parquet, payload)?,
                (None, None) => (
                    None,
                    None,
                    Some(
                        "Preserved the file digest. The payload needs a supported data mapping."
                            .to_owned(),
                    ),
                ),
                (Some(_), Some(_)) => {
                    return Err(invalid("Choose one legacy payload format for each file."));
                }
            };
            if let Some(series) = &series {
                let identity = (
                    series.mapping.provider.clone(),
                    series.mapping.series_key.clone(),
                );
                if !series_ids.insert(identity) {
                    return Err(invalid(
                        "Multiple legacy datasets map to the same provider and series key.",
                    ));
                }
            }
            tables.push(ImportedTable {
                code: fingerprint.code.clone(),
                file_sha256: spec.sha256,
                file_bytes,
                rows_verified,
                series,
                review,
            });
        }
        if !declarations.is_empty() {
            return Err(invalid(
                "The export declares files outside the legacy snapshot.",
            ));
        }
        let import_sha256 = digest(&(VERSION, &snapshot, &tables))?;
        Ok(ImportedSnapshot {
            schema_version,
            snapshot,
            captured_at,
            imported_at,
            import_sha256,
            tables,
        })
    }
}

impl FileSpec {
    pub fn from_payload(
        fingerprint: &Fingerprint,
        filename: String,
        payload: Vec<u8>,
        mapping: Option<Mapping>,
    ) -> Result<Self> {
        validate_filename(&filename)?;
        let sha256 = sha256(&payload);
        let (csv, parquet) =
            match filename.rsplit_once('.').map(|(_, extension)| extension) {
                Some("csv") => {
                    let mut reader = csv::Reader::from_reader(payload.as_slice());
                    let header = reader
                        .headers()
                        .map_err(|error| invalid(error.to_string()))?;
                    let index_columns = header.len().checked_sub(fingerprint.columns).ok_or_else(
                        || {
                            invalid(format!(
                                "The CSV for {:?} has fewer columns than the legacy fingerprint.",
                                fingerprint.code
                            ))
                        },
                    )?;
                    (
                        Some(CsvSpec {
                            index_columns,
                            mapping,
                        }),
                        None,
                    )
                }
                Some("parquet") => (
                    None,
                    Some(ParquetSpec {
                        index_columns: parquet_payload::pandas_index_columns(payload)?,
                        mapping,
                    }),
                ),
                _ => return Err(invalid("Use a CSV or Parquet legacy table.")),
            };
        Ok(Self {
            code: fingerprint.code.clone(),
            filename,
            sha256,
            csv,
            parquet,
        })
    }
}

impl Snapshot {
    fn verify(&self) -> Result<DateTime<Utc>> {
        validate_text("Legacy job ID", &self.job_id)?;
        if self
            .datasets
            .windows(2)
            .any(|pair| pair[0].code >= pair[1].code)
        {
            return Err(invalid(
                "Legacy dataset codes must be distinct and canonical.",
            ));
        }
        let mut rows = 0_usize;
        let mut columns = 0;
        for table in &self.datasets {
            validate_text("Legacy dataset code", &table.code)?;
            if table.columns != table.column_names.len()
                || !table
                    .content_hash
                    .strip_prefix("sha256:")
                    .is_some_and(valid_sha256)
            {
                return Err(invalid(
                    "The legacy frame fingerprint has an invalid shape or hash.",
                ));
            }
            rows = rows
                .checked_add(table.rows)
                .ok_or_else(|| invalid("Legacy row count is too large."))?;
            columns = columns.max(table.columns);
        }
        if self.rows != rows || self.columns != columns {
            return Err(invalid(
                "Legacy snapshot totals disagree with its frame fingerprints.",
            ));
        }
        let fingerprint = serde_json::json!({
            "job_id": self.job_id,
            "rows": self.rows,
            "columns": self.columns,
            "datasets": self.datasets,
        });
        let canonical = serde_json::to_string(&fingerprint)?;
        let mut ascii = String::with_capacity(canonical.len());
        for character in canonical.chars() {
            if character <= '~' {
                ascii.push(character);
            } else {
                for code in character.encode_utf16(&mut [0; 2]) {
                    write!(ascii, "\\u{code:04x}").expect("writing to a string succeeds");
                }
            }
        }
        if self.snapshot_id != format!("sha256:{}", sha256(ascii.as_bytes())) {
            return Err(invalid(
                "The BEACON 6.2.4 snapshot fingerprint does not match its ID.",
            ));
        }
        timestamp(&self.created_at)
            .ok_or_else(|| invalid("The legacy snapshot has an invalid capture time."))
    }
}

impl ImportedSnapshot {
    pub fn verify(&self) -> Result<()> {
        if self.schema_version != VERSION
            || self.captured_at != self.snapshot.verify()?
            || self.imported_at < self.captured_at
            || self.import_sha256 != digest(&(VERSION, &self.snapshot, &self.tables))?
        {
            return Err(invalid(
                "The stored legacy snapshot does not match its import evidence.",
            ));
        }
        Ok(())
    }

    pub fn as_of(&self, cutoff: DateTime<Utc>) -> View<'_> {
        let tables = (self.captured_at <= cutoff).then(|| {
            self.tables
                .iter()
                .map(|table| TableView {
                    code: &table.code,
                    file_sha256: &table.file_sha256,
                    rows_verified: table.rows_verified,
                    mapping: table.series.as_ref().map(|series| &series.mapping),
                    rows: table.series.as_ref().map(|series| {
                        series
                            .rows
                            .iter()
                            .filter(|row| row.period <= cutoff)
                            .collect()
                    }),
                    review: table.review.as_deref(),
                })
                .collect()
        });
        View {
            snapshot_id: &self.snapshot.snapshot_id,
            import_sha256: &self.import_sha256,
            capture_basis: "legacy_certified_snapshot",
            captured_at: self.captured_at,
            imported_at: self.imported_at,
            cutoff,
            available: tables.is_some(),
            tables,
        }
    }
}

#[derive(Debug, Serialize)]
pub struct View<'a> {
    pub snapshot_id: &'a str,
    pub import_sha256: &'a str,
    pub capture_basis: &'static str,
    pub captured_at: DateTime<Utc>,
    pub imported_at: DateTime<Utc>,
    pub cutoff: DateTime<Utc>,
    pub available: bool,
    pub tables: Option<Vec<TableView<'a>>>,
}

#[derive(Debug, Serialize)]
pub struct TableView<'a> {
    pub code: &'a str,
    pub file_sha256: &'a str,
    pub rows_verified: Option<usize>,
    pub mapping: Option<&'a Mapping>,
    pub rows: Option<Vec<&'a Row>>,
    pub review: Option<&'a str>,
}

fn validate_filename(name: &str) -> Result<()> {
    if name.is_empty()
        || name.starts_with('.')
        || !name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-'))
    {
        return Err(invalid(
            "A legacy payload must be a single filename inside the export folder.",
        ));
    }
    Ok(())
}

type Parsed = (Option<usize>, Option<Series>, Option<String>);

fn parse_csv(fingerprint: &Fingerprint, details: CsvSpec, payload: &[u8]) -> Result<Parsed> {
    let mut reader = csv::Reader::from_reader(payload);
    let header = reader
        .headers()
        .map_err(|error| invalid(error.to_string()))?
        .clone();
    if header.len() != details.index_columns.saturating_add(fingerprint.columns)
        || !header
            .iter()
            .skip(details.index_columns)
            .eq(fingerprint.column_names.iter().map(String::as_str))
    {
        return Err(invalid(format!(
            "CSV columns for {:?} disagree with its legacy fingerprint.",
            fingerprint.code
        )));
    }
    let mut rows = Vec::new();
    let mut row_count = 0;
    let (mapping, policy_review) = match details.mapping {
        Some(mapping) => {
            let review = mapping_review(&fingerprint.code, &mapping);
            (Some(mapping), review)
        }
        None => (None, None),
    };
    let mapped = if let Some(mapping) = mapping.filter(|_| policy_review.is_none()) {
        Some((column_positions(&header, &mapping)?, mapping))
    } else {
        None
    };
    for record in reader.records() {
        let record = record.map_err(|error| invalid(error.to_string()))?;
        row_count += 1;
        if let Some(((period, value, entities), _)) = &mapped {
            let period = timestamp(&record[*period]).ok_or_else(|| {
                invalid(format!("Invalid reporting time at data row {row_count}."))
            })?;
            let entities: Vec<_> = entities
                .iter()
                .map(|&column| record[column].to_owned())
                .collect();
            let raw = record[*value].trim();
            let value = if raw.is_empty() {
                None
            } else {
                Some(
                    raw.parse::<f64>()
                        .ok()
                        .filter(|number| number.is_finite())
                        .ok_or_else(|| {
                            invalid(format!(
                                "Invalid observation value at data row {row_count}."
                            ))
                        })?,
                )
            };
            rows.push(Row {
                period,
                entities,
                value,
            });
        }
    }
    if row_count != fingerprint.rows {
        return Err(invalid(format!(
            "CSV row count for {:?} disagrees with its legacy fingerprint.",
            fingerprint.code
        )));
    }
    let Some((_, mapping)) = mapped else {
        let review = policy_review.unwrap_or(
            "CSV shape is verified. Supply an explicit series mapping to query observations.",
        );
        return Ok((Some(row_count), None, Some(review.to_owned())));
    };
    Ok((
        Some(row_count),
        Some(projected_series(fingerprint, mapping, rows)?),
        None,
    ))
}

fn projected_series(
    fingerprint: &Fingerprint,
    mapping: Mapping,
    mut rows: Vec<Row>,
) -> Result<Series> {
    let date_extent = (
        rows.iter().map(|r| r.period).min(),
        rows.iter().map(|r| r.period).max(),
    );
    for (recorded, measured) in [
        (fingerprint.first_date.as_deref(), date_extent.0),
        (fingerprint.last_date.as_deref(), date_extent.1),
    ] {
        if let Some(date) = recorded
            && timestamp(date).is_none_or(|stated| Some(stated) != measured)
        {
            return Err(invalid(
                "Mapped dates disagree with the legacy fingerprint.",
            ));
        }
    }
    rows.sort_unstable_by(|a, b| (a.period, &a.entities).cmp(&(b.period, &b.entities)));
    if rows
        .iter()
        .any(|row| row.entities.iter().any(|entity| entity.trim().is_empty()))
        || rows
            .windows(2)
            .any(|pair| pair[0].period == pair[1].period && pair[0].entities == pair[1].entities)
    {
        return Err(invalid(
            "Ambiguous time and entity key in the mapped series.",
        ));
    }
    Ok(Series { mapping, rows })
}

fn mapping_review(code: &str, mapping: &Mapping) -> Option<&'static str> {
    let upper = code.to_ascii_uppercase();
    if mapping.provider.eq_ignore_ascii_case("BIS")
        && (upper.contains("CREDIT_GAP") || upper.contains("CREDIT_RATIO"))
    {
        return Some("Legacy BIS gap and ratio rows need original dimensions before migration.");
    }
    if mapping.provider.eq_ignore_ascii_case("FRED")
        && (upper == "FRED_REPO_RATE"
            || mapping.series_key == "RRPONTSYD" && mapping.unit != Unit::UsdBillions)
    {
        return Some("Legacy repo rate values need unit and series review.");
    }
    None
}

type Positions = (usize, usize, Vec<usize>);

fn column_positions(header: &csv::StringRecord, mapping: &Mapping) -> Result<Positions> {
    for (name, value) in [
        ("Provider", &mapping.provider),
        ("Series key", &mapping.series_key),
        ("Source", &mapping.source),
        ("Terms", &mapping.terms),
    ] {
        validate_text(name, value)?;
    }
    let mut used = BTreeSet::new();
    let mut position = |column: &str| {
        let matches: Vec<_> = header
            .iter()
            .enumerate()
            .filter(|(_, name)| *name == column)
            .collect();
        match matches.as_slice() {
            [(index, _)] if used.insert(*index) => Ok(*index),
            _ => Err(invalid(format!(
                "Legacy column {column:?} must identify a unique, unused field."
            ))),
        }
    };
    let period = position(&mapping.period_column)?;
    let value = position(&mapping.value_column)?;
    let entities = mapping
        .entity_columns
        .iter()
        .map(|column| position(column))
        .collect::<Result<_>>()?;
    Ok((period, value, entities))
}

fn timestamp(text: &str) -> Option<DateTime<Utc>> {
    DateTime::parse_from_rfc3339(text)
        .map(|time| time.to_utc())
        .ok()
        .or_else(|| {
            DateTime::parse_from_str(text, "%Y-%m-%d %H:%M:%S%.f%:z")
                .ok()
                .map(|time| time.to_utc())
        })
        .or_else(|| {
            NaiveDateTime::parse_from_str(text, "%Y-%m-%dT%H:%M:%S%.f")
                .ok()
                .map(|time| time.and_utc())
        })
        .or_else(|| {
            NaiveDateTime::parse_from_str(text, "%Y-%m-%d %H:%M:%S%.f")
                .ok()
                .map(|time| time.and_utc())
        })
        .or_else(|| {
            text.parse::<NaiveDate>()
                .ok()?
                .and_hms_opt(0, 0, 0)
                .map(|time| time.and_utc())
        })
}
