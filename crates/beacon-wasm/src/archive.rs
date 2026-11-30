use std::collections::BTreeMap;

use anyhow::{Context, Result, ensure};
use beacon_core::legacy::{self, exposure, jobs, prepare};
use beacon_core::{Error, Unit};
use chrono::Utc;
use js_sys::{Array, Uint8Array};
use serde::Deserialize;
use serde_json::{Value, json};
use wasm_bindgen::prelude::*;

const MAX_BYTES: u32 = 64 * 1024 * 1024;
const MAX_MANIFEST: usize = 1024 * 1024;

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Options {
    original: bool,
    mappings: Option<String>,
    unit: Option<Unit>,
    instance: Option<String>,
}

#[wasm_bindgen]
pub fn import_archive(
    kind: &str,
    manifest: &str,
    files: Array,
    options: Option<String>,
) -> std::result::Result<String, JsValue> {
    let execute = || {
        ensure!(
            manifest.len() <= MAX_MANIFEST,
            "The archive settings exceed 1 MiB."
        );
        let options: Options = options
            .as_deref()
            .map(serde_json::from_str)
            .transpose()?
            .unwrap_or_default();
        let mut bytes = 0u32;
        let mut supplied = BTreeMap::new();
        for item in files.iter() {
            let pair: Array = item
                .dyn_into()
                .map_err(|_| anyhow::anyhow!("An archive file must have a name and bytes."))?;
            let name = pair
                .get(0)
                .as_string()
                .context("An archive file is missing its name.")?;
            let data: Uint8Array = pair
                .get(1)
                .dyn_into()
                .map_err(|_| anyhow::anyhow!("An archive file is missing its bytes."))?;
            bytes = bytes
                .checked_add(data.length())
                .filter(|&size| size <= MAX_BYTES)
                .context("Choose up to 64 MiB of archive files at a time.")?;
            ensure!(
                supplied.insert(name, data).is_none(),
                "Choose each related file once."
            );
        }
        Ok(serde_json::to_string(&parse(
            kind, manifest, supplied, options,
        )?)?)
    };
    execute().map_err(|error: anyhow::Error| JsValue::from_str(&error.to_string()))
}

fn selected(
    files: &mut BTreeMap<String, Uint8Array>,
    name: &str,
) -> beacon_core::Result<Uint8Array> {
    files.remove(name).ok_or_else(|| {
        Error::Invalid(format!(
            "Choose the related file {name} with the archive settings."
        ))
    })
}

fn parse(
    kind: &str,
    manifest: &str,
    mut files: BTreeMap<String, Uint8Array>,
    options: Options,
) -> Result<Value> {
    let seen = Utc::now();
    Ok(match kind {
        "snapshot" => {
            let archive: legacy::Export = if options.original {
                let original: prepare::OriginalSnapshot = serde_json::from_str(manifest)?;
                let mappings = if let Some(text) = options.mappings {
                    ensure!(text.len() <= MAX_MANIFEST, "The mappings exceed 1 MiB.");
                    serde_json::from_str(&text)?
                } else {
                    BTreeMap::new()
                };
                let mut staged = BTreeMap::new();
                let archive = original.prepare(mappings, |name, destination| {
                    let source = selected(&mut files, name)?;
                    let bytes = source.to_vec();
                    staged.insert(destination.to_owned(), source);
                    Ok(bytes)
                })?;
                ensure!(
                    files.is_empty(),
                    "Select only the payload files listed in the original snapshot."
                );
                files = staged;
                archive
            } else {
                serde_json::from_str(manifest)?
            };
            let entry = archive.import(seen, |name| Ok(selected(&mut files, name)?.to_vec()))?;
            json!({"slot": "legacy", "entry": entry, "key": entry.snapshot.snapshot_id})
        }
        "exposure" => {
            let entry = if options.original {
                let original: exposure::Manifest = serde_json::from_str(manifest)?;
                ensure!(
                    files.len() == 1,
                    "Select the one normalized exposure matrix."
                );
                let (name, matrix) = files
                    .pop_first()
                    .context("Select the normalized exposure matrix.")?;
                let (extension, format) = prepare::table_format(&name)?;
                let payload = matrix.to_vec();
                exposure::Export::from_matrix(
                    original,
                    format!("matrix.{extension}"),
                    format,
                    options.unit,
                    &payload,
                )
                .import(seen, |_| Ok(payload))?
            } else {
                let archive: exposure::Export = serde_json::from_str(manifest)?;
                archive.import(seen, |name| Ok(selected(&mut files, name)?.to_vec()))?
            };
            json!({
                "slot": "legacy_exposures", "entry": entry,
                "key": [entry.manifest.source_institution, entry.manifest.uploaded_at],
            })
        }
        "job" => {
            let archive: jobs::Export = if options.original {
                let instance = options
                    .instance
                    .filter(|label| !label.trim().is_empty())
                    .context(
                        "Give this legacy installation a name so its jobs keep their identity.",
                    )?;
                ensure!(
                    files.len() <= jobs::MAX_ARTIFACTS,
                    "Select at most {} job attachments.",
                    jobs::MAX_ARTIFACTS
                );
                let artifacts = files
                    .iter()
                    .map(|(name, bytes)| {
                        jobs::ArtifactSpec::from_payload(name.clone(), &bytes.to_vec())
                    })
                    .collect::<beacon_core::Result<Vec<_>>>()?;
                jobs::Export::from_record(instance, serde_json::from_str(manifest)?, artifacts)
            } else {
                serde_json::from_str(manifest)?
            };
            let entry = archive.import(seen, |name, size| {
                let payload = selected(&mut files, name)?;
                if payload.length() as usize != size {
                    return Err(Error::Invalid(format!(
                        "The size of {name} differs from the archive settings."
                    )));
                }
                Ok(payload.to_vec())
            })?;
            json!({"slot": "legacy_jobs", "entry": entry, "key": entry.archive_id})
        }
        _ => anyhow::bail!("Choose a snapshot, exposure, or completed job export."),
    })
}
