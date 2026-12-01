pub mod backup;
pub mod bea;
pub mod calibration;
mod clearing;
pub mod custom_source;
pub mod estimation;
pub mod failures;
pub mod filings;
pub mod fire_sale;
pub mod funding;
mod ingest;
pub mod layered;
pub mod legacy;
pub mod liquidity;
pub mod locations;
mod model;
pub mod monitoring;
pub mod news;
pub mod outlook;
pub mod portfolio;
pub mod primary_credit;
pub mod queue;
pub mod regulatory;
mod regulatory_factors;
pub mod scenario;
pub mod study;
mod vintage;

pub use clearing::{
    Assumptions, ClearingResult, EndowmentOverride, InstitutionResult, Run, Solver,
};
pub use ingest::Batch;
pub use model::{
    Cadence, DataKind, Endowment, Liability, Manifest, NetworkEdition, Observation, Orientation,
    Unit,
};
pub use vintage::{
    Certificate, Certified, Clock, Dataset, EXAMPLE_AFTER, EXAMPLE_BEFORE, ImportSummary, Receipt,
    Vintage,
};

use chrono::{DateTime, NaiveDate, Utc};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::fmt::Write;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("The job stopped at a solver checkpoint.")]
    Stopped,
    #[error("{0}")]
    Invalid(String),
    #[error(transparent)]
    Json(#[from] serde_json::Error),
}

pub type Result<T> = std::result::Result<T, Error>;

fn invalid(message: impl Into<String>) -> Error {
    Error::Invalid(message.into())
}

pub fn sha256(bytes: &[u8]) -> String {
    let mut hex = String::with_capacity(64);
    for byte in Sha256::digest(bytes) {
        write!(hex, "{byte:02x}").expect("writing to a String cannot fail");
    }
    hex
}

fn valid_sha256(hash: &str) -> bool {
    hash.len() == 64
        && hash
            .bytes()
            .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
}

fn digest(value: &impl Serialize) -> Result<String> {
    Ok(sha256(&serde_json::to_vec(value)?))
}

/// A date means the entire UTC day. An instant must include its UTC offset.
pub fn parse_cutoff(value: &str) -> Result<DateTime<Utc>> {
    let value = value.trim();
    if let Ok(date) = value.parse::<NaiveDate>() {
        return Ok(date
            .and_hms_nano_opt(23, 59, 59, 999_999_999)
            .expect("end of UTC day")
            .and_utc());
    }
    DateTime::parse_from_rfc3339(value)
        .map(|instant| instant.to_utc())
        .map_err(|_| {
            invalid("Enter an as-of date (YYYY-MM-DD) or an RFC 3339 timestamp with offset.")
        })
}
