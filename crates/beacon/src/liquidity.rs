use std::path::Path;

use anyhow::{Context, Result, ensure};
use beacon_core::liquidity::weekly;
use beacon_core::liquidity::{self, Batch, Input, Report, Selection};
use chrono::{NaiveDate, Utc};

use crate::monitoring::{provider_agent, response_body_limited};
use crate::store::read_bounded;

pub(crate) fn yesterday() -> NaiveDate {
    Utc::now()
        .date_naive()
        .pred_opt()
        .expect("yesterday exists")
}

pub(crate) fn fit(
    selection: Selection,
    mut progress: impl FnMut(usize, usize, &str),
) -> Result<Report> {
    ensure!(
        selection.through <= yesterday(),
        "Choose a date through yesterday so providers have time to publish."
    );
    let requests = liquidity::plan(&selection)?;
    let agent = provider_agent();
    let mut batches = Vec::with_capacity(requests.len());
    for request in &requests {
        progress(batches.len(), requests.len(), request.label);
        let response = agent
            .get(&request.url)
            .header("Accept", request.accept)
            .call();
        let body = response_body_limited(response, request.max_bytes as u64)
            .map_err(|(_, message)| anyhow::anyhow!(message))
            .with_context(|| {
                format!(
                    "{} ({} to {})",
                    request.label, request.part.from, request.part.through
                )
            })?;
        batches
            .push(Batch::collect(request.part, &body, Utc::now()).with_context(|| request.label)?);
    }
    progress(
        batches.len(),
        requests.len(),
        "Training on earlier sessions and scoring later dates…",
    );
    Ok(Report::fit(Input { selection, batches })?)
}

pub(crate) fn replay(path: &Path) -> Result<Report> {
    let report: Report = serde_json::from_slice(&read_bounded(path, 32 * 1024 * 1024)?)?;
    Ok(report.replay()?)
}

pub(crate) fn replay_weekly(path: &Path) -> Result<weekly::Report> {
    let report: weekly::Report = serde_json::from_slice(&read_bounded(path, 32 * 1024 * 1024)?)?;
    Ok(report.replay()?)
}
