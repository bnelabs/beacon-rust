use std::collections::BTreeMap;

use chrono::{Datelike, NaiveDate};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::{Feed, RawObservation, Window, cftc, imf, ofr_repo};
use crate::{Result, invalid};

const FDIC_CERT: u32 = 628;
const FDIC_FIELDS: &str = "CERT,REPDTE,DEPDOM";
const FDIC_LIMIT: &str = "16";
const WORLD_BANK_SOURCE: &str = "2";
const WORLD_BANK_INDICATOR: &str = "FD.AST.PRVT.GD.ZS";
const WORLD_BANK_MEASURE: &str = "Domestic credit to private sector by banks (% of GDP)";
const WORLD_BANK_LIMIT: u16 = 20;

#[derive(Debug, Serialize)]
pub struct PublicRequest {
    pub url: &'static str,
    pub parameters: BTreeMap<&'static str, String>,
}

/// Requests without credentials that are identical in the Mac and browser apps.
pub fn public_request(feed: Feed, window: Window) -> Option<PublicRequest> {
    match feed {
        Feed::FdicChaseDeposits => Some(PublicRequest {
            url: "https://api.fdic.gov/banks/financials",
            parameters: [
                ("filters", fdic_filter(window)),
                ("fields", FDIC_FIELDS.into()),
                ("limit", FDIC_LIMIT.into()),
                ("sort_by", "REPDTE".into()),
                ("sort_order", "DESC".into()),
                ("format", "json".into()),
            ]
            .into_iter()
            .collect(),
        }),
        Feed::WorldBankUsBankCredit => Some(PublicRequest {
            url: "https://api.worldbank.org/v2/country/USA/indicator/FD.AST.PRVT.GD.ZS",
            parameters: [
                (
                    "date",
                    format!("{}:{}", window.from.year(), window.through.year()),
                ),
                ("source", WORLD_BANK_SOURCE.into()),
                ("format", "json".into()),
                ("per_page", WORLD_BANK_LIMIT.to_string()),
            ]
            .into_iter()
            .collect(),
        }),
        Feed::CftcTreasuryNetShort => Some(cftc::treasury_request(window)),
        Feed::ImfUsHouseholdDebt => Some(imf::household_debt_request()),
        Feed::NyFedOvernightRrp => Some(super::reverse_repo::request(window)),
        Feed::OfrDvpOvernight
        | Feed::OfrDvpOver30
        | Feed::OfrDvpOvernightFinal
        | Feed::OfrDvpOver30Final => Some(ofr_repo::request(feed, window)),
        _ => super::ecb_supervision::request(feed, window),
    }
}

fn fdic_filter(window: Window) -> String {
    format!(
        "CERT:{FDIC_CERT} AND REPDTE:[{} TO {}]",
        window.from.format("%Y%m%d"),
        window.through.format("%Y%m%d")
    )
}

#[derive(Deserialize)]
struct FdicResponse {
    meta: FdicMetadata,
    totals: FdicTotals,
    data: Vec<FdicEntry>,
}

#[derive(Deserialize)]
struct FdicMetadata {
    total: usize,
    parameters: FdicParameters,
}

#[derive(Deserialize)]
struct FdicParameters {
    filters: String,
    fields: String,
    limit: String,
}

#[derive(Deserialize)]
struct FdicTotals {
    count: usize,
}

#[derive(Deserialize)]
struct FdicEntry {
    data: FdicRow,
}

#[derive(Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
struct FdicRow {
    id: String,
    cert: u32,
    repdte: String,
    depdom: Value,
}

pub(super) fn parse_fdic(window: Window, raw: &[u8]) -> Result<Vec<RawObservation>> {
    let response: FdicResponse =
        serde_json::from_slice(raw).map_err(|_| invalid("The FDIC response could not be read."))?;
    let request = &response.meta.parameters;
    if request.filters != fdic_filter(window)
        || request.fields != FDIC_FIELDS
        || request.limit != FDIC_LIMIT
        || response.meta.total != response.data.len()
        || response.totals.count != response.data.len()
    {
        return Err(invalid(
            "FDIC returned a different request scope or an incomplete result.",
        ));
    }
    response
        .data
        .into_iter()
        .map(|FdicEntry { data: row }| {
            if row.cert != FDIC_CERT || row.id != format!("{FDIC_CERT}_{}", row.repdte) {
                return Err(invalid("FDIC returned a different institution or row identity."));
            }
            let period = NaiveDate::parse_from_str(&row.repdte, "%Y%m%d")
                .map_err(|_| invalid("An FDIC report has an invalid date."))?;
            if row.repdte.len() != 8 {
                return Err(invalid("An FDIC report has an invalid date."));
            }
            let value = if row.depdom.is_null() {
                None
            } else {
                let thousands = row
                    .depdom
                    .as_u64()
                    .filter(|&amount| amount < (1 << 53))
                    .ok_or_else(|| invalid("FDIC domestic deposits need a whole amount in thousands of US dollars."))?;
                Some(thousands as f64 / 1_000_000.0)
            };
            Ok(RawObservation { period, value, published_at: None })
        })
        .collect()
}

#[derive(Deserialize)]
struct WorldBankPage {
    page: u16,
    pages: u16,
    per_page: u16,
    total: usize,
    sourceid: String,
}

#[derive(Deserialize)]
struct WorldBankLabel {
    id: String,
    value: String,
}

#[derive(Deserialize)]
struct WorldBankRow {
    indicator: WorldBankLabel,
    country: WorldBankLabel,
    countryiso3code: String,
    date: String,
    value: Value,
    unit: String,
    obs_status: String,
}

pub(super) fn parse_world_bank(window: Window, raw: &[u8]) -> Result<Vec<RawObservation>> {
    let (page, rows): (WorldBankPage, Vec<WorldBankRow>) = serde_json::from_slice(raw)
        .map_err(|_| invalid("The World Bank response could not be read."))?;
    if page.page != 1
        || page.pages != 1
        || page.per_page != WORLD_BANK_LIMIT
        || page.total != rows.len()
        || page.sourceid != WORLD_BANK_SOURCE
    {
        return Err(invalid(
            "The World Bank returned an incomplete page or a different data source.",
        ));
    }
    let mut observations = Vec::new();
    for row in rows {
        if row.indicator.id != WORLD_BANK_INDICATOR
            || row.indicator.value != WORLD_BANK_MEASURE
            || row.country.id != "US"
            || row.country.value != "United States"
            || row.countryiso3code != "USA"
        {
            return Err(invalid(
                "The World Bank returned a different country, indicator or unit.",
            ));
        }
        let year = row
            .date
            .parse::<i32>()
            .ok()
            .filter(|year| {
                row.date.len() == 4 && (window.from.year()..=window.through.year()).contains(year)
            })
            .ok_or_else(|| invalid("The World Bank returned a year outside the request."))?;
        let period = NaiveDate::from_ymd_opt(year, 12, 31)
            .ok_or_else(|| invalid("A World Bank observation has an invalid year."))?;
        // The provider selects full years. The contract uses year-end labels.
        if !(window.from..=window.through).contains(&period) {
            continue;
        }
        if !row.unit.is_empty() || !row.obs_status.is_empty() {
            return Err(invalid(
                "The World Bank returned unexpected units or an observation status.",
            ));
        }
        let value = if row.value.is_null() {
            None
        } else {
            Some(
                row.value
                    .as_f64()
                    .filter(|&amount| amount.is_finite() && amount >= 0.0)
                    .ok_or_else(|| {
                        invalid("A World Bank credit-to-GDP value could not be verified.")
                    })?,
            )
        };
        observations.push(RawObservation {
            period,
            value,
            published_at: None,
        });
    }
    Ok(observations)
}
