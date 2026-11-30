use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, ensure};
use beacon_core::Unit;
use beacon_core::legacy::prepare::{OriginalSnapshot, recorded_filename, table_format};
use beacon_core::legacy::{Mapping, exposure, jobs};
use chrono::Utc;
use serde::{Serialize, de::DeserializeOwned};

use super::{MAX_MANIFEST, MAX_PAYLOAD, read_payload, read_regular_file};
use crate::export;

const MANIFEST_NAME: &str = "export.json";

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
    let snapshot: OriginalSnapshot = read_json(original)?;
    let mappings: BTreeMap<String, Mapping> =
        mappings.map(read_json).transpose()?.unwrap_or_default();
    let source_dir = original
        .parent()
        .context("Choose the original manifest file.")?;
    let staging = export::stage_export(destination)?;
    let mut count = 0;
    let portable = snapshot.prepare(mappings, |source, name| {
        let copy = || -> Result<Vec<u8>> {
            let bytes = read_regular_file(&source_dir.join(source), MAX_PAYLOAD)?;
            export::write_bytes(&bytes, &staging.path().join(name))?;
            Ok(bytes)
        };
        count += 1;
        copy().map_err(|error| beacon_core::Error::Invalid(format!("{error:#}")))
    })?;
    let portable = write_manifest(staging.path(), &portable)?;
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
    let (extension, format) = table_format(filename(source)?)?;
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
    let name = recorded_filename(recorded)?;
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

fn read_json<T: DeserializeOwned>(path: &Path) -> Result<T> {
    serde_json::from_slice(&read_regular_file(path, MAX_MANIFEST)?)
        .with_context(|| format!("Read legacy JSON from {}", path.display()))
}

fn write_manifest<T: Serialize + DeserializeOwned>(staging: &Path, value: &T) -> Result<T> {
    let path = staging.join(MANIFEST_NAME);
    export::write_json(value, &path)?;
    read_json(&path)
}
