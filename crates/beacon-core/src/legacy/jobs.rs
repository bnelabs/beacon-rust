use std::collections::BTreeSet;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use super::validate_filename;
use crate::model::validate_id;
use crate::{Result, digest, invalid, sha256, valid_sha256};

const VERSION: u32 = 1;
pub const MAX_ARTIFACT_BYTES: usize = 64 * 1024 * 1024;
pub const MAX_ARTIFACTS: usize = 32;

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Export {
    schema_version: u32,
    instance: String,
    job: Record,
    artifacts: Vec<ArtifactSpec>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Record {
    pub id: i64,
    pub job_type: String,
    pub celery_task_id: Option<String>,
    pub status: Status,
    pub progress: Option<f64>,
    pub current_step: Option<String>,
    pub parameters: Option<Map<String, Value>>,
    pub result: Option<Map<String, Value>>,
    pub error_message: Option<String>,
    pub user_friendly_error: Option<String>,
    pub created_at: DateTime<Utc>,
    pub started_at: Option<DateTime<Utc>>,
    pub completed_at: Option<DateTime<Utc>>,
    pub peak_memory_mb: Option<f64>,
    pub execution_time_seconds: Option<f64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Pending,
    Running,
    Completed,
    Failed,
}

impl Status {
    pub fn label(self) -> &'static str {
        match self {
            Self::Pending => "Pending",
            Self::Running => "Running",
            Self::Completed => "Completed",
            Self::Failed => "Failed",
        }
    }
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ArtifactSpec {
    pub filename: String,
    pub sha256: String,
    pub byte_size: usize,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Artifact {
    pub spec: ArtifactSpec,
    #[serde(with = "artifact_payload")]
    bytes: Vec<u8>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ArchivedJob {
    pub schema_version: u32,
    pub instance: String,
    pub job: Record,
    pub archive_id: String,
    pub import_sha256: String,
    pub imported_at: DateTime<Utc>,
    pub artifacts: Vec<Artifact>,
}

impl Export {
    pub fn from_record(instance: String, job: Record, artifacts: Vec<ArtifactSpec>) -> Self {
        Self {
            schema_version: VERSION,
            instance,
            job,
            artifacts,
        }
    }

    pub fn import(
        mut self,
        imported_at: DateTime<Utc>,
        mut read: impl FnMut(&str, usize) -> Result<Vec<u8>>,
    ) -> Result<ArchivedJob> {
        if self.schema_version != VERSION {
            return Err(invalid("Unsupported legacy job archive version."));
        }
        self.job.validate(&self.instance, imported_at)?;
        self.artifacts
            .sort_unstable_by(|a, b| a.filename.cmp(&b.filename));
        validate_artifacts(self.artifacts.iter())?;
        let mut artifacts = Vec::with_capacity(self.artifacts.len());
        for spec in self.artifacts {
            let bytes = read(&spec.filename, spec.byte_size)?;
            let artifact = Artifact { spec, bytes };
            artifact.verify()?;
            artifacts.push(artifact);
        }
        let archive_id = digest(&(VERSION, &self.instance, self.job.id))?;
        let mut archive = ArchivedJob {
            schema_version: VERSION,
            instance: self.instance,
            job: self.job,
            archive_id,
            import_sha256: String::new(),
            imported_at,
            artifacts,
        };
        archive.import_sha256 = archive.calculate_digest()?;
        Ok(archive)
    }
}

impl ArtifactSpec {
    pub fn from_payload(filename: String, bytes: &[u8]) -> Result<Self> {
        validate_filename(&filename)?;
        Ok(Self {
            filename,
            sha256: sha256(bytes),
            byte_size: bytes.len(),
        })
    }
}

impl Record {
    fn validate(&self, instance: &str, imported_at: DateTime<Utc>) -> Result<()> {
        validate_id("Legacy instance label", instance)?;
        validate_id("Legacy job type", &self.job_type)?;
        if matches!(self.status, Status::Pending | Status::Running) {
            return Err(invalid("Export the legacy job after it finishes or fails."));
        }
        if self.id < 1
            || self.created_at > imported_at
            || self
                .started_at
                .is_some_and(|time| !(self.created_at..=imported_at).contains(&time))
            || self.completed_at.is_some_and(|time| {
                !(self.started_at.unwrap_or(self.created_at)..=imported_at).contains(&time)
            })
            || self
                .progress
                .is_some_and(|value| !(0.0..=100.0).contains(&value))
            || [self.peak_memory_mb, self.execution_time_seconds]
                .into_iter()
                .flatten()
                .any(|value| !value.is_finite() || value < 0.0)
        {
            return Err(invalid(
                "The legacy job has an invalid ID, timing, progress or resource record.",
            ));
        }
        Ok(())
    }
}

impl ArchivedJob {
    pub fn verify(&self) -> Result<()> {
        if self.schema_version != VERSION
            || self.archive_id != digest(&(VERSION, &self.instance, self.job.id))?
            || self.import_sha256 != self.calculate_digest()?
        {
            return Err(invalid(
                "The stored legacy job does not match its archive evidence.",
            ));
        }
        self.job.validate(&self.instance, self.imported_at)?;
        validate_artifacts(self.artifacts.iter().map(|artifact| &artifact.spec))?;
        for artifact in &self.artifacts {
            artifact.verify()?;
        }
        Ok(())
    }

    fn calculate_digest(&self) -> Result<String> {
        let specs: Vec<_> = self
            .artifacts
            .iter()
            .map(|artifact| &artifact.spec)
            .collect();
        digest(&(VERSION, &self.instance, &self.job, &specs))
    }
}

impl Artifact {
    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }

    fn verify(&self) -> Result<()> {
        if self.spec.byte_size != self.bytes.len() || self.spec.sha256 != sha256(&self.bytes) {
            return Err(invalid(format!(
                "Archived artifact {:?} does not match its declared size or SHA-256.",
                self.spec.filename
            )));
        }
        Ok(())
    }
}

fn validate_artifacts<'a>(specs: impl ExactSizeIterator<Item = &'a ArtifactSpec>) -> Result<()> {
    if specs.len() > MAX_ARTIFACTS {
        return Err(invalid("The archive declares too many job artifacts."));
    }
    let mut names = BTreeSet::new();
    let mut total = 0_usize;
    for spec in specs {
        validate_filename(&spec.filename)?;
        let supported = spec.filename.rsplit_once('.').is_some_and(|(_, ext)| {
            matches!(
                ext,
                "json" | "csv" | "parquet" | "pdf" | "xlsx" | "txt" | "md"
            )
        });
        if !supported || !valid_sha256(&spec.sha256) || !names.insert(spec.filename.to_lowercase())
        {
            return Err(invalid(
                "Job artifacts need distinct data or report filenames and valid SHA-256 digests.",
            ));
        }
        total = total.saturating_add(spec.byte_size);
        if total > MAX_ARTIFACT_BYTES {
            return Err(invalid("The declared job artifacts exceed 64 MiB."));
        }
    }
    Ok(())
}

mod artifact_payload {
    use base64::{Engine, display::Base64Display, engine::general_purpose::STANDARD};
    use serde::{Deserialize, Deserializer, Serializer, de::Error};

    use super::MAX_ARTIFACT_BYTES;

    pub(super) fn serialize<S: Serializer>(value: &[u8], serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(&Base64Display::new(value, &STANDARD))
    }

    pub(super) fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<Vec<u8>, D::Error> {
        let encoded = std::borrow::Cow::<str>::deserialize(deserializer)?;
        if encoded.len() > MAX_ARTIFACT_BYTES.div_ceil(3) * 4 {
            return Err(Error::custom(
                "An encoded job artifact exceeds the size limit.",
            ));
        }
        STANDARD.decode(encoded.as_bytes()).map_err(Error::custom)
    }
}
