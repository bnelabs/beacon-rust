use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::Path;

use anyhow::{Context, Result};
use beacon_core::{Orientation, Run};
use chrono::{DateTime, Utc};
use rustix::fs::{CWD, RenameFlags, renameat_with};
use serde::Serialize;

pub(crate) fn write_json(value: &impl Serialize, destination: &Path) -> Result<()> {
    write_new_file(destination, |file| {
        let mut output = BufWriter::new(file);
        serde_json::to_writer_pretty(&mut output, value)?;
        output.write_all(b"\n")?;
        output.flush()?;
        Ok(())
    })
}

pub(crate) fn write_bytes(bytes: &[u8], destination: &Path) -> Result<()> {
    write_new_file(destination, |file| Ok(file.write_all(bytes)?))
}

fn write_new_file(destination: &Path, write: impl FnOnce(&mut File) -> Result<()>) -> Result<()> {
    let parent = destination
        .parent()
        .filter(|path| !path.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let mut staged = tempfile::NamedTempFile::new_in(parent)?;
    write(staged.as_file_mut())?;
    staged.as_file().sync_all()?;
    staged
        .persist_noclobber(destination)
        .with_context(|| format!("Save a new file at {}", destination.display()))?;
    Ok(())
}

pub fn write(run: &Run, destination: &Path) -> Result<()> {
    write_bundle(run, destination, false)
}

pub(crate) fn write_report(run: &Run, destination: &Path) -> Result<()> {
    write_bundle(run, destination, true)
}

pub(crate) fn write_scenario_result(
    report: &beacon_core::scenario::Report,
    destination: &Path,
) -> Result<()> {
    let staging = stage_export(destination)?;
    write_json(report, &staging.path().join("result.json"))?;
    publish_folder(staging.path(), destination, "scenario result")
}

pub(crate) fn write_starter_files(destination: &Path) -> Result<()> {
    write_dataset_files(
        destination,
        &[
            (
                "manifest.json",
                include_bytes!("../../../fixtures/three-bank/manifest.json").as_slice(),
            ),
            (
                "observations.csv",
                include_bytes!("../../../fixtures/three-bank/observations.csv").as_slice(),
            ),
            (
                "exposures.csv",
                include_bytes!("../../../fixtures/three-bank/exposures.csv").as_slice(),
            ),
        ],
        "starter files",
    )
}

pub(crate) fn write_study_files(destination: &Path) -> Result<()> {
    write_dataset_files(destination, &beacon_core::study::FILES, "study files")
}

fn write_dataset_files(destination: &Path, files: &[(&str, &[u8])], label: &str) -> Result<()> {
    let staging = stage_export(destination)?;
    for (name, bytes) in files {
        write_bytes(bytes, &staging.path().join(name))?;
    }
    publish_folder(staging.path(), destination, label)
}

pub(crate) fn stage_export(destination: &Path) -> Result<tempfile::TempDir> {
    let parent = destination
        .parent()
        .filter(|path| !path.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    tempfile::Builder::new()
        .prefix(".beacon-export-")
        .tempdir_in(parent)
        .with_context(|| format!("Create export in {}", parent.display()))
}

fn write_bundle(run: &Run, destination: &Path, report: bool) -> Result<()> {
    let staging = stage_export(destination)?;
    let mut json = BufWriter::new(File::create(staging.path().join("result.json"))?);
    serde_json::to_writer_pretty(&mut json, run)?;
    json.write_all(b"\n")?;
    json.flush()?;
    json.get_ref().sync_all()?;

    let csv_file = File::create(staging.path().join("result.csv"))?;
    let mut csv = csv::Writer::from_writer(&csv_file);
    let network = run
        .inputs
        .network
        .as_ref()
        .context("Run has no network edition.")?;
    let override_ = run.assumptions.endowment_override.as_ref();
    for row in &run.result.institutions {
        csv.serialize(ExportRow {
            schema_version: run.schema_version,
            dataset_id: &run.inputs.manifest.dataset_id,
            data_kind: run.inputs.manifest.data_kind,
            as_of: run.inputs.as_of,
            certificate_policy: &run.certificate.policy_version,
            input_digest: &run.certificate.input_digest,
            scenario_digest: &run.scenario_digest,
            network_provider: &run.inputs.manifest.network.provider,
            network_key: &run.inputs.manifest.network.network_key,
            network_period: network.data.period,
            network_revision: network.data.revision,
            published_at: network.data.published_at,
            first_seen_at: network.receipt.first_seen_at,
            certified_at: run.certificate.certified_at,
            network_certified_at: network.receipt.certified_at,
            timestamp_basis: network.receipt.clock,
            unit: run.inputs.manifest.network.unit,
            orientation: run.inputs.manifest.network.orientation,
            solver_version: &run.solver.version,
            initial_payments: &run.solver.initial_payments,
            allocation: &run.solver.allocation,
            unlisted_liabilities: &run.solver.unlisted_liabilities,
            absolute_tolerance: run.solver.absolute_tolerance,
            relative_tolerance: run.solver.relative_tolerance,
            max_iterations: run.solver.max_iterations,
            override_institution: override_.map(|change| change.institution.as_str()),
            override_amount: override_.map(|change| change.amount),
            iterations: run.result.iterations,
            converged: run.result.converged,
            residual_max_abs: run.result.residual_max_abs,
            total_nominal: run.result.total_nominal,
            total_paid: run.result.total_paid,
            total_shortfall: run.result.total_shortfall,
            institution: &row.institution,
            endowment: row.endowment,
            nominal: row.nominal,
            paid: row.paid,
            received: row.received,
            shortfall: row.shortfall,
            creditor_loss: row.creditor_loss,
            defaulted: row.defaulted,
            first_default_iteration: row.first_default_iteration,
            residual: row.residual,
            tolerance: row.tolerance,
        })?;
    }
    csv.flush()?;
    csv_file.sync_all()?;
    if report {
        crate::reports::write(run, staging.path())?;
    }
    publish_folder(staging.path(), destination, "result")
}

pub(crate) fn publish_folder(staging: &Path, destination: &Path, contents: &str) -> Result<()> {
    renameat_with(CWD, staging, CWD, destination, RenameFlags::NOREPLACE)
        .with_context(|| format!("Publish {contents} folder {}", destination.display()))?;
    Ok(())
}

#[derive(Serialize)]
struct ExportRow<'a> {
    schema_version: u32,
    dataset_id: &'a str,
    data_kind: beacon_core::DataKind,
    as_of: DateTime<Utc>,
    certificate_policy: &'a str,
    input_digest: &'a str,
    scenario_digest: &'a str,
    network_provider: &'a str,
    network_key: &'a str,
    network_period: chrono::NaiveDate,
    network_revision: u32,
    published_at: Option<DateTime<Utc>>,
    first_seen_at: DateTime<Utc>,
    certified_at: Option<DateTime<Utc>>,
    network_certified_at: DateTime<Utc>,
    timestamp_basis: beacon_core::Clock,
    unit: beacon_core::Unit,
    orientation: Orientation,
    solver_version: &'a str,
    initial_payments: &'a str,
    allocation: &'a str,
    unlisted_liabilities: &'a str,
    absolute_tolerance: f64,
    relative_tolerance: f64,
    max_iterations: u32,
    override_institution: Option<&'a str>,
    override_amount: Option<f64>,
    iterations: u32,
    converged: bool,
    residual_max_abs: f64,
    total_nominal: f64,
    total_paid: f64,
    total_shortfall: f64,
    institution: &'a str,
    endowment: f64,
    nominal: f64,
    paid: f64,
    received: f64,
    shortfall: f64,
    creditor_loss: f64,
    defaulted: bool,
    first_default_iteration: Option<u32>,
    residual: f64,
    tolerance: f64,
}
