use std::path::{Path, PathBuf};

use anyhow::{Context, Result, ensure};
use beacon_core::outlook::{Archive, Input, MAX_WORKBOOK_BYTES, Report};
use chrono::Utc;

use crate::monitoring::{provider_agent, response_body_limited};
use crate::store::read_bounded;

pub(crate) fn fit(workbooks: &[PathBuf], mut progress: impl FnMut(usize, &str)) -> Result<Report> {
    let archives = archives(workbooks, &mut progress)?;
    progress(3, "Comparing earlier forecasts across all three indicators");
    Ok(Report::fit(Input {
        schema_version: 1,
        archives,
    })?)
}

pub(crate) fn archives(
    workbooks: &[PathBuf],
    mut progress: impl FnMut(usize, &str),
) -> Result<Vec<Archive>> {
    ensure!(
        workbooks.is_empty() || workbooks.len() == 3,
        "Choose the industrial production, housing starts and payrolls workbooks in that order."
    );
    let agent = workbooks.is_empty().then(provider_agent);
    let mut archives = Vec::with_capacity(3);
    for (index, indicator) in Archive::sources().enumerate() {
        progress(index, indicator.label());
        let bytes = if let Some(agent) = &agent {
            let call = agent
                .get(indicator.download())
                .header(
                    "Accept",
                    "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
                )
                .call();
            response_body_limited(call, MAX_WORKBOOK_BYTES)
                .map_err(|(_, message)| anyhow::anyhow!(message))
                .with_context(|| format!("Collect the {} workbook", indicator.label()))?
        } else {
            read_bounded(&workbooks[index], MAX_WORKBOOK_BYTES)
                .with_context(|| format!("Read the {} workbook", indicator.label()))?
        };
        archives.push(
            Archive::read(indicator, &bytes, Utc::now())
                .with_context(|| format!("Check the {} source", indicator.label()))?,
        );
    }
    Ok(archives)
}

pub(crate) fn replay(path: &Path) -> Result<Report> {
    let report: Report = serde_json::from_slice(&read_bounded(path, 4 * 1024 * 1024)?)?;
    Ok(report.replay()?)
}
