use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail, ensure};
use beacon_core::Unit;
use beacon_core::legacy::{Export, FileSpec, Mapping, Snapshot, exposure, jobs};
use chrono::Utc;
use serde::{Deserialize, Serialize, de::DeserializeOwned};

use super::{MAX_MANIFEST, MAX_PAYLOAD, read_payload, read_regular_file};
use crate::export;

const MANIFEST_NAME: &str = "export.json";

#[derive(Deserialize)]
struct OriginalSnapshot {
    #[serde(flatten)]
    fingerprint: serde_json::Value,
    files: BTreeMap<String, String>,
    payload_bytes: Option<usize>,
    #[serde(rename = "root")]
    _source_root: Option<String>,
}

#[derive(Serialize)]
pub(crate) struct WrittenExport {
    manifest: PathBuf,
    payload_files: usize,
    import_sha256: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    tables_for_review: Option<usize>,
}

pub(crate) fn snapshot(
    original: &Path,
    mappings: Option<&Path>,
    destination: &Path,
) -> Result<WrittenExport> {
    let OriginalSnapshot {
        fingerprint,
        mut files,
        payload_bytes,
        ..
    } = read_json(original)?;
    let mut snapshot: Snapshot =
        serde_json::from_value(fingerprint).context("Read the original snapshot fingerprint.")?;
    snapshot
        .datasets
        .sort_unstable_by(|a, b| a.code.cmp(&b.code));
    let mut mappings: BTreeMap<String, Mapping> =
        mappings.map(read_json).transpose()?.unwrap_or_default();
    let staging = export::stage_export(destination)?;
    let mut declarations = Vec::new();
    let mut source_names = BTreeSet::new();
    let mut copied_bytes = 0_usize;
    for (index, table) in snapshot.datasets.iter().enumerate() {
        let recorded_path = files
            .remove(&table.code)
            .with_context(|| format!("The snapshot does not name a file for {:?}.", table.code))?;
        let source = adjacent_file(original, &recorded_path)?;
        ensure!(
            source_names.insert(filename(&source)?.to_lowercase()),
            "Multiple tables name the same original payload."
        );
        let (extension, _) = data_format(&source)?;
        let name = format!("table-{:03}.{extension}", index + 1);
        let bytes = read_regular_file(&source, MAX_PAYLOAD)?;
        copied_bytes = copied_bytes
            .checked_add(bytes.len())
            .context("The combined snapshot payload size is too large.")?;
        export::write_bytes(&bytes, &staging.path().join(&name))?;
        declarations.push(FileSpec::from_payload(
            table,
            name,
            bytes,
            mappings.remove(&table.code),
        )?);
    }
    // Some job responses carry a reference to snapshot.json in addition to the tables.
    files.remove("snapshot.json");
    ensure!(
        files.is_empty(),
        "The snapshot names a file outside its dataset list."
    );
    ensure!(
        mappings.is_empty(),
        "A mapping names a dataset outside this snapshot."
    );
    ensure!(
        payload_bytes.is_none_or(|expected| expected == copied_bytes),
        "The copied payload size differs from the original snapshot."
    );
    let count = declarations.len();
    let portable = write_manifest(
        staging.path(),
        &Export::from_snapshot(snapshot, declarations)?,
    )?;
    let checked = portable.import(Utc::now(), |filename| {
        read_payload(staging.path(), filename, MAX_PAYLOAD)
    })?;
    let review = checked
        .tables
        .iter()
        .filter(|table| table.review.is_some())
        .count();
    export::publish_folder(staging.path(), destination, "legacy snapshot")?;
    Ok(WrittenExport {
        manifest: destination.join(MANIFEST_NAME),
        payload_files: count,
        import_sha256: checked.import_sha256,
        tables_for_review: Some(review),
    })
}

pub(crate) fn exposure(
    original: &Path,
    matrix: Option<&Path>,
    unit: Option<Unit>,
    destination: &Path,
) -> Result<WrittenExport> {
    let manifest: exposure::Manifest = read_json(original)?;
    let adjacent;
    let source = match matrix {
        Some(source) => source,
        None => {
            adjacent = adjacent_file(original, manifest.matrix_filename())?;
            &adjacent
        }
    };
    let (extension, format) = data_format(source)?;
    let staged_name = format!("matrix.{extension}");
    let bytes = read_regular_file(source, MAX_PAYLOAD)?;
    let portable =
        exposure::Export::from_matrix(manifest, staged_name.clone(), format, unit, &bytes);
    let staging = export::stage_export(destination)?;
    export::write_bytes(&bytes, &staging.path().join(staged_name))?;
    drop(bytes);
    let portable = write_manifest(staging.path(), &portable)?;
    let checked = portable.import(Utc::now(), |filename| {
        read_payload(staging.path(), filename, MAX_PAYLOAD)
    })?;
    export::publish_folder(staging.path(), destination, "legacy exposure")?;
    Ok(WrittenExport {
        manifest: destination.join(MANIFEST_NAME),
        payload_files: 1,
        import_sha256: checked.import_sha256,
        tables_for_review: None,
    })
}

pub(crate) fn job(
    original: &Path,
    instance: String,
    attachments: &[PathBuf],
    destination: &Path,
) -> Result<WrittenExport> {
    ensure!(
        attachments.len() <= jobs::MAX_ARTIFACTS,
        "Provide at most {} legacy job attachments.",
        jobs::MAX_ARTIFACTS,
    );
    let job: jobs::Record = read_json(original)?;
    let staging = export::stage_export(destination)?;
    let mut artifacts = Vec::new();
    let mut names = BTreeSet::from([MANIFEST_NAME.to_owned()]);
    let mut remaining = jobs::MAX_ARTIFACT_BYTES;
    for source in attachments {
        let name = filename(source)?;
        ensure!(
            names.insert(name.to_ascii_lowercase()),
            "Use distinct attachment names and reserve export.json for the manifest."
        );
        let bytes = read_regular_file(source, remaining)?;
        remaining -= bytes.len();
        artifacts.push(jobs::ArtifactSpec::from_payload(name.to_owned(), &bytes)?);
        export::write_bytes(&bytes, &staging.path().join(name))?;
    }
    let portable = write_manifest(
        staging.path(),
        &jobs::Export::from_record(instance, job, artifacts),
    )?;
    let checked = portable.import(Utc::now(), |filename, size| {
        read_payload(staging.path(), filename, size)
    })?;
    export::publish_folder(staging.path(), destination, "legacy job")?;
    Ok(WrittenExport {
        manifest: destination.join(MANIFEST_NAME),
        payload_files: attachments.len(),
        import_sha256: checked.import_sha256,
        tables_for_review: None,
    })
}

fn adjacent_file(manifest: &Path, recorded: &str) -> Result<PathBuf> {
    let name = filename(Path::new(recorded))?;
    let directory = manifest
        .parent()
        .context("Choose the original manifest file.")?;
    Ok(directory.join(name))
}

fn filename(path: &Path) -> Result<&str> {
    path.file_name()
        .and_then(|name| name.to_str())
        .context("A legacy file needs a filename that can be written as text.")
}

fn data_format(path: &Path) -> Result<(&'static str, exposure::Format)> {
    match path.extension().and_then(|value| value.to_str()) {
        Some(extension) if extension.eq_ignore_ascii_case("csv") => {
            Ok(("csv", exposure::Format::Csv))
        }
        Some(extension) if extension.eq_ignore_ascii_case("parquet") => {
            Ok(("parquet", exposure::Format::Parquet))
        }
        _ => bail!("Choose a legacy table or matrix in CSV or Parquet format."),
    }
}

fn read_json<T: DeserializeOwned>(path: &Path) -> Result<T> {
    serde_json::from_slice(&read_regular_file(path, MAX_MANIFEST)?)
        .with_context(|| format!("Read legacy JSON from {}", path.display()))
}

fn write_manifest<T: Serialize + DeserializeOwned>(staging: &Path, value: &T) -> Result<T> {
    let path = staging.join(MANIFEST_NAME);
    export::write_json(value, &path)?;
    read_json(&path)
}
