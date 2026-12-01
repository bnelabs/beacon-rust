use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, ensure};
use beacon_core::outlook::monthly::{Input, Plan, Report};
use clap::Subcommand;

use crate::store::{Store, read_bounded};

pub(crate) const MAX_REPORT_BYTES: u64 = 32 * 1024 * 1024;

#[derive(Subcommand)]
pub(crate) enum Command {
    /// Refit the prespecified payroll study using the original monthly workbooks.
    Reference {
        #[arg(long, num_args = 3, value_names = ["PRODUCTION", "HOUSING", "PAYROLLS"])]
        workbooks: Vec<PathBuf>,
        #[arg(long)]
        output: Option<PathBuf>,
    },
    /// Fit a one-month comparison from saved sources using their local receipt history.
    Saved {
        #[arg(long)]
        target: String,
        #[arg(long, required = true, num_args = 1..=7, value_name = "SOURCE_ID")]
        signals: Vec<String>,
        #[arg(long, num_args = 5, required = true, value_names = ["FIRST", "CAL_START", "CAL_END", "EVAL_START", "EVAL_END"])]
        months: Vec<String>,
        #[arg(long)]
        output: Option<PathBuf>,
    },
    /// Fit an input JSON file produced by the workbench.
    Fit {
        input: PathBuf,
        #[arg(long)]
        output: Option<PathBuf>,
    },
    /// Verify an exported report and reproduce its calculations offline.
    Replay { report: PathBuf },
}

pub(crate) fn command(db: &Path, command: Command) -> Result<()> {
    match command {
        Command::Reference { workbooks, output } => {
            let report = reference(&workbooks)?;
            deliver(&report, output.as_deref())
        }
        Command::Saved {
            target,
            signals,
            months,
            output,
        } => {
            let dates: [&str; 5] = months
                .iter()
                .map(String::as_str)
                .collect::<Vec<_>>()
                .try_into()
                .map_err(|_| anyhow::anyhow!("Supply the five calendar months."))?;
            let report = saved(db, Plan::from_months(dates)?, target, &signals)?;
            deliver(&report, output.as_deref())
        }
        Command::Fit { input, output } => {
            let input = serde_json::from_slice(&read_bounded(&input, MAX_REPORT_BYTES)?)?;
            deliver(&Report::fit(input)?, output.as_deref())
        }
        Command::Replay { report } => crate::print_json(&replay(&report)?),
    }
}

pub(crate) fn reference(workbooks: &[PathBuf]) -> Result<Report> {
    let archives = crate::outlook::archives(workbooks, |_, _| {})?;
    Ok(Report::fit(Input::reference(archives))?)
}

pub(crate) fn saved(db: &Path, plan: Plan, target: String, signals: &[String]) -> Result<Report> {
    let ids: BTreeSet<_> = signals
        .iter()
        .map(String::as_str)
        .chain(std::iter::once(target.as_str()))
        .collect();
    ensure!(
        ids.len() == signals.len() + 1 && (2..=8).contains(&ids.len()),
        "Choose one target and one to seven distinct companion sources."
    );
    let mut histories = Store::readonly_custom_sources(db)?;
    histories.retain(|history| ids.contains(history.source().id.as_str()));
    ensure!(
        histories.len() == ids.len(),
        "A selected source no longer exists in this workspace."
    );
    Ok(Report::fit(Input::workspace(plan, target, histories))?)
}

pub(crate) fn replay(path: &Path) -> Result<Report> {
    let report: Report = serde_json::from_slice(&read_bounded(path, MAX_REPORT_BYTES)?)
        .context("Read a monthly forecast report")?;
    Ok(report.replay()?)
}

fn deliver(report: &Report, output: Option<&Path>) -> Result<()> {
    if let Some(path) = output {
        crate::export::write_json(report, path)?;
        crate::print_json(&report.summary())
    } else {
        crate::print_json(report)
    }
}
