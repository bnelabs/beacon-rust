use std::path::Path;

use anyhow::{Context, Result};
use beacon_core::{Certificate, Dataset, EndowmentOverride, Run, Vintage, parse_cutoff, study};
use serde::Serialize;

use crate::store::{Store, read_bounded};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Selection {
    Imported(String),
    Example,
    PublicStudy,
}

#[derive(Serialize)]
pub struct Preview {
    pub certificate: Certificate,
    pub inputs: Vintage,
}

impl Preview {
    pub(crate) fn missing_observations(&self) -> usize {
        self.inputs
            .observations
            .iter()
            .filter(|row| row.data.value.is_none())
            .count()
    }
}

pub fn preview(db: &Path, selection: &Selection, cutoff: &str) -> Result<Preview> {
    let cutoff = parse_cutoff(cutoff)?;
    let data = match selection {
        Selection::Imported(id) => Store::open(db)?.dataset(id)?,
        Selection::Example => Dataset::example()?,
        Selection::PublicStudy => study::dataset()?,
    };
    inspect(&data, cutoff)
}

pub(crate) fn inspect(data: &Dataset, cutoff: chrono::DateTime<chrono::Utc>) -> Result<Preview> {
    let inputs = data.as_of(cutoff);
    let certificate = inputs.certify()?;
    Ok(Preview {
        certificate,
        inputs,
    })
}

pub fn parse_endowment(value: &str) -> Result<EndowmentOverride> {
    let (institution, amount) = value
        .split_once('=')
        .context("Use INSTITUTION=AMOUNT for the endowment override.")?;
    Ok(EndowmentOverride {
        institution: institution.to_owned(),
        amount: amount
            .parse()
            .context("Enter a numeric endowment amount.")?,
    })
}

pub fn replay(path: &Path) -> Result<Run> {
    let bytes = read_bounded(path, 256 * 1024 * 1024)?;
    let report: Run = serde_json::from_slice(&bytes)
        .with_context(|| format!("Read run at {}", path.display()))?;
    Ok(report.replay()?)
}
