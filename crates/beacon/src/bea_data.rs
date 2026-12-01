use anyhow::{Result, anyhow, bail};
use beacon_core::bea::{Archive, MAX_JSON_BYTES, MAX_WORKBOOK_BYTES, WORKBOOK_URL, Workbook};
use chrono::Utc;
use serde_json::{Value, json};
use std::path::Path;

use crate::{
    monitoring::{provider_agent, response_body_limited},
    store::{Store, read_bounded},
};

pub(crate) fn refresh(workspace: &Path) -> Result<(Archive, usize)> {
    let response = provider_agent()
        .get(WORKBOOK_URL)
        .header(
            "Accept",
            "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        )
        .call();
    let body = response_body_limited(response, MAX_WORKBOOK_BYTES as u64)
        .map_err(|(_, error)| anyhow!(error))?;
    let received = Utc::now();
    let workbook = Workbook::parse(&body, received)?;
    Store::open(workspace)?.accept_bea(workbook, received)
}

pub(crate) fn import(workspace: &Path, path: &Path) -> Result<(Archive, usize)> {
    let suffix = path
        .extension()
        .and_then(|value| value.to_str())
        .unwrap_or_default();
    let workbook = match suffix.to_ascii_lowercase().as_str() {
        "xlsx" => {
            let bytes = read_bounded(path, MAX_WORKBOOK_BYTES as u64)?;
            Workbook::parse(&bytes, Utc::now())?
        }
        "json" => Workbook::from_json(&read_bounded(path, MAX_JSON_BYTES as u64)?)?,
        _ => bail!("Choose the official BEA XLSX workbook or a verified workbook copy in JSON."),
    };
    Store::open(workspace)?.accept_bea(workbook, Utc::now())
}

pub(crate) fn summary((archive, added): &(Archive, usize)) -> Value {
    json!({
        "releases_added": added,
        "releases_saved": archive.len(),
        "content_sha256": archive.content_sha256,
    })
}
