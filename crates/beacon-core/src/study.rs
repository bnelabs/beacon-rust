//! Pinned public exposures and a reproducible liquidity sensitivity study.

use crate::{Assumptions, Batch, Dataset, EndowmentOverride, Result};

pub const ID: &str = "bis-march-2023";
pub const KNOWN_BY: &str = "2026-11-30";
pub const SHOCKED_SYSTEM: &str = "FR";
const RECEIVED_AT: &str = "2026-11-30T15:46:36Z";
const MANIFEST: &[u8] = include_bytes!("../../../examples/bis-march-2023/manifest.json");
const OBSERVATIONS: &[u8] = include_bytes!("../../../examples/bis-march-2023/observations.csv");
const EXPOSURES: &[u8] = include_bytes!("../../../examples/bis-march-2023/exposures.csv");

pub const FILES: [(&str, &[u8]); 5] = [
    ("manifest.json", MANIFEST),
    ("observations.csv", OBSERVATIONS),
    ("exposures.csv", EXPOSURES),
    (
        "bis-claims.csv",
        include_bytes!("../../../examples/bis-march-2023/bis-claims.csv"),
    ),
    (
        "README.md",
        include_bytes!("../../../examples/bis-march-2023/README.md"),
    ),
];

pub fn dataset() -> Result<Dataset> {
    let batch = Batch::parse(MANIFEST, OBSERVATIONS, EXPOSURES)?;
    let received = RECEIVED_AT.parse().expect("pinned receipt time");
    let (dataset, _) = Dataset::import(None, batch, received, received)?;
    Ok(dataset)
}

pub fn funding_freeze() -> Assumptions {
    Assumptions {
        endowment_override: Some(EndowmentOverride {
            institution: SHOCKED_SYSTEM.to_owned(),
            amount: 0.0,
        }),
    }
}
