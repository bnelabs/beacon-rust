use chrono::{Datelike, NaiveDate};
use serde::Deserialize;

use super::{
    Feed, RawObservation, Window, csv_rows, pinned::PublicRequest, public_value, quarter_end,
};
use crate::{Result, invalid};

pub(super) fn request(feed: Feed, window: Window) -> Option<PublicRequest> {
    let url = match feed {
        Feed::EcbBankLcr => {
            "https://data-api.ecb.europa.eu/service/data/SUP/Q.B01.W0._Z.I3017._T.SII._Z._Z._Z.PCT.C"
        }
        Feed::EcbBankCet1 => {
            "https://data-api.ecb.europa.eu/service/data/SUP/Q.B01.W0._Z.I4008._T.SII._Z._Z._Z.PCT.C"
        }
        Feed::EcbBankNpl => {
            "https://data-api.ecb.europa.eu/service/data/SUP/Q.B01.W0._Z.I7005._T.SII._Z._Z._Z.PCT.C"
        }
        _ => return None,
    };
    Some(PublicRequest {
        url,
        parameters: [
            ("startPeriod", quarter(window.from)),
            ("endPeriod", quarter(window.through)),
            ("format", "csvdata".into()),
        ]
        .into_iter()
        .collect(),
    })
}

fn quarter(date: NaiveDate) -> String {
    format!("{:04}-Q{}", date.year(), date.month0() / 3 + 1)
}

#[derive(Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
struct Row {
    key: String,
    freq: String,
    ref_area: String,
    count_area: String,
    counterpart_sector: String,
    cb_item: String,
    sbs_breakdown: String,
    sbs_di_1: String,
    sbs_di_2: String,
    cb_exp_type: String,
    data_type: String,
    bs_suffix: String,
    sbs_sample_type: String,
    time_period: String,
    time_format: String,
    obs_value: String,
    obs_status: String,
    conf_status: String,
    unit_measure: String,
    unit_mult: i8,
}

pub(super) fn parse(feed: Feed, body: &[u8]) -> Result<Vec<RawObservation>> {
    let expected_key = feed.contract().series_key;
    csv_rows(body, "ECB supervisory statistics", |row: Row| {
        let dimensions = [
            "SUP",
            &row.freq,
            &row.ref_area,
            &row.count_area,
            &row.counterpart_sector,
            &row.cb_item,
            &row.sbs_breakdown,
            &row.sbs_di_1,
            &row.sbs_di_2,
            &row.cb_exp_type,
            &row.data_type,
            &row.bs_suffix,
            &row.sbs_sample_type,
        ];
        if row.key != expected_key || !expected_key.split('.').eq(dimensions) {
            return Err(invalid(
                "ECB returned a different supervisory series or reporting group.",
            ));
        }
        if row.unit_measure != "PC" || row.unit_mult != 0 || row.time_format != "P3M" {
            return Err(invalid(
                "ECB supervisory statistics must use quarter-end percentages with no multiplier.",
            ));
        }
        let value = public_value(&row.obs_value, &row.obs_status, &row.conf_status)?;
        if value.is_some_and(|number| match feed {
            Feed::EcbBankLcr => number < 0.0,
            Feed::EcbBankNpl => !(0.0..=100.0).contains(&number),
            _ => false,
        }) {
            return Err(invalid("ECB supervisory ratio is outside its definition."));
        }
        let period = quarter_end(&row.time_period)
            .ok_or_else(|| invalid("ECB supervisory observation has an invalid quarter."))?;
        Ok(RawObservation {
            period,
            value,
            published_at: None,
        })
    })
}
