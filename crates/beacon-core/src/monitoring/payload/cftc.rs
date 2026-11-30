use chrono::NaiveDateTime;
use serde::Deserialize;

use super::{RawObservation, Window, pinned::PublicRequest};
use crate::{Result, invalid};

const TREASURY_CODE: &str = "043602";
const TREASURY_LIMIT: usize = 64;
const TREASURY_FIELDS: &str = "id,cftc_contract_market_code,market_and_exchange_names,report_date_as_yyyy_mm_dd,open_interest_all,lev_money_positions_long,lev_money_positions_short,lev_money_positions_spread";

pub(in crate::monitoring) fn treasury_request(window: Window) -> PublicRequest {
    let filter = format!(
        "cftc_contract_market_code='{TREASURY_CODE}' AND report_date_as_yyyy_mm_dd between '{}T00:00:00' and '{}T23:59:59'",
        window.from, window.through
    );
    PublicRequest {
        url: "https://publicreporting.cftc.gov/resource/gpe5-46if.json",
        parameters: [
            ("$select", TREASURY_FIELDS.into()),
            ("$where", filter),
            ("$order", "report_date_as_yyyy_mm_dd ASC".into()),
            ("$limit", TREASURY_LIMIT.to_string()),
        ]
        .into_iter()
        .collect(),
    }
}

#[derive(Deserialize)]
struct TreasuryRow {
    id: String,
    cftc_contract_market_code: String,
    market_and_exchange_names: String,
    report_date_as_yyyy_mm_dd: String,
    open_interest_all: String,
    lev_money_positions_long: String,
    lev_money_positions_short: String,
    lev_money_positions_spread: String,
}

pub(super) fn parse_treasury(body: &[u8]) -> Result<Vec<RawObservation>> {
    let rows: Vec<TreasuryRow> = serde_json::from_slice(body)
        .map_err(|_| invalid("The CFTC futures-only response could not be read."))?;
    if rows.len() >= TREASURY_LIMIT {
        return Err(invalid("The CFTC response reached its row limit."));
    }
    rows.into_iter()
        .map(|row| {
            let day = NaiveDateTime::parse_from_str(
                &row.report_date_as_yyyy_mm_dd,
                "%Y-%m-%dT%H:%M:%S%.f",
            )
            .ok()
            .filter(|date| date.time() == chrono::NaiveTime::MIN)
            .map(|date| date.date())
            .ok_or_else(|| invalid("A CFTC position report has an invalid observation date."))?;
            let name = row.market_and_exchange_names.trim();
            if row.cftc_contract_market_code != TREASURY_CODE
                || !matches!(
                    name,
                    "UST 10Y NOTE - CHICAGO BOARD OF TRADE"
                        | "10-YEAR U.S. TREASURY NOTES - CHICAGO BOARD OF TRADE"
                )
                || row.id != format!("{}{TREASURY_CODE}F", day.format("%y%m%d"))
            {
                return Err(invalid(
                    "The CFTC returned a different contract, exchange or report type.",
                ));
            }
            let open = contracts(&row.open_interest_all)?;
            let long = contracts(&row.lev_money_positions_long)?;
            let short = contracts(&row.lev_money_positions_short)?;
            let spread = contracts(&row.lev_money_positions_spread)?;
            if long + spread > open || short + spread > open {
                return Err(invalid(
                    "The CFTC trader positions exceed total open interest.",
                ));
            }
            Ok(RawObservation {
                period: day,
                value: Some((short - long) as f64),
                published_at: None,
            })
        })
        .collect()
}

fn contracts(raw: &str) -> Result<i64> {
    raw.parse::<u32>()
        .map(i64::from)
        .map_err(|_| invalid("The CFTC positions need whole, nonnegative contract counts."))
}
