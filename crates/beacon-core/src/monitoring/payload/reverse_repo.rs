use std::collections::{BTreeMap, BTreeSet};

use chrono::NaiveDate;
use serde::Deserialize;

use super::{RawObservation, Window, pinned::PublicRequest};
use crate::{Result, invalid};

pub(super) fn request(window: Window) -> PublicRequest {
    PublicRequest {
        url: "https://markets.newyorkfed.org/api/rp/results/search.json",
        parameters: [
            ("startDate", window.from.to_string()),
            ("endDate", window.through.to_string()),
        ]
        .into(),
    }
}

#[derive(Deserialize)]
struct Response {
    repo: OperationList,
}

#[derive(Deserialize)]
struct OperationList {
    operations: Vec<Operation>,
}

#[derive(Deserialize)]
enum Side {
    Repo,
    #[serde(rename = "Reverse Repo")]
    ReverseRepo,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Operation {
    operation_id: String,
    operation_date: NaiveDate,
    operation_type: Side,
    term: Option<String>,
    auction_status: String,
    total_amt_accepted: Option<u64>,
    details: Option<Vec<Tranche>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Tranche {
    security_type: String,
    amt_accepted: Option<u64>,
}

pub(super) fn parse(window: Window, body: &[u8]) -> Result<Vec<RawObservation>> {
    let response: Response = serde_json::from_slice(body)
        .map_err(|_| invalid("The New York Fed operations response could not be read."))?;
    let mut operation_ids = BTreeSet::new();
    let mut totals = BTreeMap::<NaiveDate, u64>::new();
    for operation in response.repo.operations {
        if !(window.from..=window.through).contains(&operation.operation_date) {
            return Err(invalid(
                "The New York Fed returned an operation outside the requested dates.",
            ));
        }
        if !matches!(operation.operation_type, Side::ReverseRepo) {
            continue;
        }
        let term = operation
            .term
            .as_deref()
            .filter(|term| !term.trim().is_empty())
            .ok_or_else(|| invalid("A reverse repo operation is missing its term."))?;
        if term != "Overnight" {
            continue;
        }
        if operation.auction_status != "Results"
            || operation.operation_id.trim().is_empty()
            || !operation_ids.insert(operation.operation_id)
        {
            return Err(invalid(
                "The New York Fed response contains incomplete or duplicate overnight reverse repo results.",
            ));
        }
        let details = operation
            .details
            .filter(|details| !details.is_empty())
            .ok_or_else(|| {
                invalid("An overnight reverse repo result is missing its security tranches.")
            })?;

        let mut treasury = None;
        let mut verified_total = 0_u64;
        let mut securities = BTreeSet::new();
        for tranche in details {
            let accepted = tranche.amt_accepted.ok_or_else(|| {
                invalid("A reverse repo result is missing a tranche's accepted amount.")
            })?;
            if tranche.security_type.trim().is_empty()
                || !securities.insert(tranche.security_type.clone())
            {
                return Err(invalid(
                    "A reverse repo result has an unnamed or duplicate security tranche.",
                ));
            }
            verified_total = verified_total
                .checked_add(accepted)
                .ok_or_else(|| invalid("The accepted amounts exceed the supported range."))?;
            if tranche.security_type == "Treasury" {
                treasury = Some(accepted);
            }
        }
        if operation.total_amt_accepted != Some(verified_total) {
            return Err(invalid(
                "The reverse repo total differs from the sum of accepted amounts.",
            ));
        }
        if let Some(accepted) = treasury {
            let total = totals.entry(operation.operation_date).or_default();
            *total = total
                .checked_add(accepted)
                .ok_or_else(|| invalid("The daily accepted amount exceeds the supported range."))?;
        }
    }
    Ok(totals
        .into_iter()
        .map(|(period, amount)| RawObservation {
            period,
            value: Some(amount as f64 / 1_000_000_000.0),
            published_at: None,
        })
        .collect())
}
