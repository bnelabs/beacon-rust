use std::path::Path;

use anyhow::{Context, Result, ensure};
use beacon_core::liquidity::{self, Batch, Input, Report, Selection, repo, shock, weekly};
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
    include_repo_balances: bool,
    mut progress: impl FnMut(usize, usize, &str),
) -> Result<Report> {
    ensure!(
        selection.through <= yesterday(),
        "Choose a date through yesterday so providers have time to publish."
    );
    let requests = liquidity::plan(&selection)?;
    let repo_requests = include_repo_balances
        .then(|| repo::plan(&selection))
        .transpose()?;
    let total = requests.len() + repo_requests.as_ref().map_or(0, |requests| requests.len());
    let agent = provider_agent();
    let mut batches = Vec::with_capacity(requests.len());
    for request in &requests {
        progress(batches.len(), total, request.label);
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
    let repo_balances = if let Some([overnight, term]) = repo_requests {
        let mut collect = |index: usize, request: repo::Request| -> Result<repo::Batch> {
            progress(batches.len() + index, total, request.label);
            let response = agent
                .get(request.source.url)
                .query_pairs(request.source.parameters)
                .header("Accept", "application/json")
                .call();
            let body = response_body_limited(response, request.max_bytes as u64)
                .map_err(|(_, message)| anyhow::anyhow!(message))
                .with_context(|| request.label)?;
            repo::Batch::collect(request.feed, request.window, body, Utc::now())
                .with_context(|| request.label)
        };
        Some([collect(0, overnight)?, collect(1, term)?])
    } else {
        None
    };
    progress(
        total,
        total,
        "Training on earlier sessions and scoring later dates…",
    );
    Ok(Report::fit(Input {
        selection,
        batches,
        repo_balances,
    })?)
}

pub(crate) fn replay(path: &Path) -> Result<Report> {
    let report: Report = serde_json::from_slice(&read_bounded(path, 32 * 1024 * 1024)?)?;
    Ok(report.replay()?)
}

pub(crate) fn shock(path: &Path, settings: shock::Settings) -> Result<shock::Report> {
    let report = replay(path)?;
    Ok(shock::evaluate(&report.input, settings)?)
}

pub(crate) fn replay_weekly(path: &Path) -> Result<weekly::Report> {
    let report: weekly::Report = serde_json::from_slice(&read_bounded(path, 32 * 1024 * 1024)?)?;
    Ok(report.replay()?)
}
