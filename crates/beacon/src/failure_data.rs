use std::path::{Path, PathBuf};

use anyhow::{Result, anyhow};
use beacon_core::failures::{self, Collection, View};
use chrono::{DateTime, NaiveDate, Utc};
use clap::Subcommand;
use serde_json::json;

use crate::monitoring::{provider_agent, response_body_limited};
use crate::store::{Store, read_bounded};

#[derive(Subcommand)]
pub(crate) enum Command {
    /// Download and check both official FDIC sources.
    Refresh,
    /// Open the original FDIC closure list CSV and BankFind JSON offline.
    Import {
        closure_list: PathBuf,
        bankfind: PathBuf,
    },
    /// Read the edition that BEACON had received by a UTC date or time.
    Status {
        #[arg(long)]
        cutoff: Option<String>,
        #[arg(long)]
        state: Option<String>,
        #[arg(long)]
        from: Option<NaiveDate>,
        #[arg(long)]
        through: Option<NaiveDate>,
        #[arg(long)]
        csv: Option<PathBuf>,
    },
}

pub(crate) fn run(db: &Path, command: Command) -> Result<()> {
    match command {
        Command::Refresh => {
            let (view, changed) = refresh(db)?;
            crate::print_json(&json!({"changed": changed, "receipt": view.receipt}))
        }
        Command::Import {
            closure_list,
            bankfind,
        } => {
            let (view, changed) = import(db, &closure_list, &bankfind)?;
            crate::print_json(&json!({"changed": changed, "receipt": view.receipt}))
        }
        Command::Status {
            cutoff,
            state,
            from,
            through,
            csv,
        } => {
            let cutoff = cutoff
                .as_deref()
                .map(beacon_core::parse_cutoff)
                .transpose()?
                .unwrap_or_else(Utc::now);
            let mut view = status(db, cutoff)?;
            let state = state.map(|code| code.trim().to_ascii_uppercase());
            view.select(state.as_deref(), from, through)?;
            if let Some(csv) = csv {
                crate::export::write_bytes(&view.csv()?, &csv)?;
            }
            crate::print_json(&view)
        }
    }
}

pub(crate) fn status(db: &Path, cutoff: DateTime<Utc>) -> Result<View> {
    Ok(Store::readonly_failures(db)?.as_of(cutoff))
}

pub(crate) fn import(db: &Path, closure_list: &Path, bankfind: &Path) -> Result<(View, bool)> {
    let closures = read_bounded(closure_list, failures::MAX_CLOSURES_BYTES as u64)?;
    let bankfind = read_bounded(bankfind, failures::MAX_BANKFIND_BYTES as u64)?;
    save(db, &closures, &bankfind)
}

pub(crate) fn refresh(db: &Path) -> Result<(View, bool)> {
    let agent = provider_agent();
    let closures = response_body_limited(
        agent
            .get(failures::CLOSURES_URL)
            .header("Accept", "text/csv")
            .call(),
        failures::MAX_CLOSURES_BYTES as u64,
    )
    .map_err(|(_, error)| anyhow!("The FDIC closure list could not be checked. {error}"))?;
    let bankfind = response_body_limited(
        agent
            .get(failures::BANKFIND_REQUEST)
            .header("Accept", "application/json")
            .call(),
        failures::MAX_BANKFIND_BYTES as u64,
    )
    .map_err(|(_, error)| anyhow!("FDIC BankFind could not be checked. {error}"))?;
    save(db, &closures, &bankfind)
}

fn save(db: &Path, closures: &[u8], bankfind: &[u8]) -> Result<(View, bool)> {
    let received = Utc::now();
    let collection = Collection::parse(closures, bankfind, received)?;
    let (history, changed) = Store::open(db)?.accept_failures(collection)?;
    Ok((history.as_of(Utc::now().max(received)), changed))
}
