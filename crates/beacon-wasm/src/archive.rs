use std::collections::BTreeMap;

use anyhow::{Context, Result, ensure};
use beacon_core::legacy::{self, exposure, jobs};
use chrono::Utc;
use js_sys::{Array, Uint8Array};
use serde_json::{Value, json};
use wasm_bindgen::prelude::*;

const MAX_BYTES: u32 = 64 * 1024 * 1024;

#[wasm_bindgen]
pub fn import_archive(
    kind: &str,
    manifest: &str,
    files: Array,
) -> std::result::Result<String, JsValue> {
    let execute = || {
        ensure!(
            manifest.len() <= 1024 * 1024,
            "The archive settings exceed 1 MiB."
        );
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
        Ok(serde_json::to_string(&parse(kind, manifest, supplied)?)?)
    };
    execute().map_err(|error: anyhow::Error| JsValue::from_str(&error.to_string()))
}

fn parse(kind: &str, manifest: &str, mut files: BTreeMap<String, Uint8Array>) -> Result<Value> {
    let seen = Utc::now();
    let mut take = |name: &str| {
        files.remove(name).map(|file| file.to_vec()).ok_or_else(|| {
            beacon_core::Error::Invalid(format!("Choose the related file {name} with export.json."))
        })
    };
    Ok(match kind {
        "snapshot" => {
            let archive: legacy::Export = serde_json::from_str(manifest)?;
            let entry = archive.import(seen, take)?;
            json!({"slot": "legacy", "entry": entry, "key": entry.snapshot.snapshot_id})
        }
        "exposure" => {
            let archive: exposure::Export = serde_json::from_str(manifest)?;
            let entry = archive.import(seen, take)?;
            json!({
                "slot": "legacy_exposures", "entry": entry,
                "key": [entry.manifest.source_institution, entry.manifest.uploaded_at],
            })
        }
        "job" => {
            let archive: jobs::Export = serde_json::from_str(manifest)?;
            let entry = archive.import(seen, |name, size| {
                let payload = take(name)?;
                if payload.len() != size {
                    return Err(beacon_core::Error::Invalid(format!(
                        "The size of {name} differs from the archive settings."
                    )));
                }
                Ok(payload)
            })?;
            json!({"slot": "legacy_jobs", "entry": entry, "key": entry.archive_id})
        }
        _ => anyhow::bail!("Choose a snapshot, exposure, or completed job export."),
    })
}
