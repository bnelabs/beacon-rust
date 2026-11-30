use std::collections::{BTreeMap, BTreeSet};

use serde::Deserialize;

use super::{Export, FileSpec, Mapping, Snapshot, exposure::Format};
use crate::{Result, invalid};

#[derive(Deserialize)]
pub struct OriginalSnapshot {
    #[serde(flatten)]
    fingerprint: serde_json::Value,
    files: BTreeMap<String, String>,
    payload_bytes: Option<usize>,
    #[serde(rename = "root")]
    _source_root: Option<String>,
}

impl OriginalSnapshot {
    pub fn prepare(
        self,
        mut mappings: BTreeMap<String, Mapping>,
        mut copy: impl FnMut(&str, &str) -> Result<Vec<u8>>,
    ) -> Result<Export> {
        let Self {
            fingerprint,
            mut files,
            payload_bytes,
            ..
        } = self;
        let mut snapshot: Snapshot = serde_json::from_value(fingerprint)?;
        snapshot
            .datasets
            .sort_unstable_by(|a, b| a.code.cmp(&b.code));
        let mut declarations = Vec::with_capacity(snapshot.datasets.len());
        let mut source_names = BTreeSet::new();
        let mut copied_bytes = 0_usize;
        for (index, table) in snapshot.datasets.iter().enumerate() {
            let recorded_path = files.remove(&table.code).ok_or_else(|| {
                invalid(format!(
                    "The snapshot does not name a file for {:?}.",
                    table.code
                ))
            })?;
            let name = recorded_filename(&recorded_path)?;
            if !source_names.insert(name.to_lowercase()) {
                return Err(invalid("Multiple tables name the same original payload."));
            }
            let (extension, _) = table_format(name)?;
            let staged = format!("table-{:03}.{extension}", index + 1);
            let bytes = copy(name, &staged)?;
            copied_bytes = copied_bytes
                .checked_add(bytes.len())
                .ok_or_else(|| invalid("The combined snapshot payload size is too large."))?;
            declarations.push(FileSpec::from_payload(
                table,
                staged,
                bytes,
                mappings.remove(&table.code),
            )?);
        }
        files.remove("snapshot.json");
        if !files.is_empty() {
            return Err(invalid(
                "The snapshot names a file outside its dataset list.",
            ));
        }
        if !mappings.is_empty() {
            return Err(invalid("A mapping names a dataset outside this snapshot."));
        }
        if payload_bytes.is_some_and(|expected| expected != copied_bytes) {
            return Err(invalid(
                "The copied payload size differs from the original snapshot.",
            ));
        }
        Export::from_snapshot(snapshot, declarations)
    }
}

pub fn recorded_filename(recorded: &str) -> Result<&str> {
    recorded
        .rsplit(['/', '\\'])
        .next()
        .filter(|name| !name.is_empty() && !matches!(*name, "." | "..") && !name.contains('\0'))
        .ok_or_else(|| invalid("A legacy file needs a filename that can be written as text."))
}

pub fn table_format(name: &str) -> Result<(&'static str, Format)> {
    match name.rsplit_once('.').map(|(_, extension)| extension) {
        Some(extension) if extension.eq_ignore_ascii_case("csv") => Ok(("csv", Format::Csv)),
        Some(extension) if extension.eq_ignore_ascii_case("parquet") => {
            Ok(("parquet", Format::Parquet))
        }
        _ => Err(invalid(
            "Choose a legacy table or matrix in CSV or Parquet format.",
        )),
    }
}
