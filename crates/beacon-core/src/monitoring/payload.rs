mod cftc;
pub(super) mod fred;
mod imf;
pub(super) mod pinned;

use std::collections::BTreeMap;

use chrono::{DateTime, Datelike, Months, NaiveDate, Utc};
use serde::{Deserialize, de::DeserializeOwned};

use super::{Feed, ResponseEvidence, ResponseFormat, Window};
use crate::ingest::normalized_float;
use crate::model::Observation;
use crate::{Result, invalid, sha256};

#[derive(Debug)]
pub struct ProviderBatch {
    pub(super) feed: Feed,
    pub(super) rows: Vec<Observation>,
    pub(super) evidence: ResponseEvidence,
}

struct RawObservation {
    period: NaiveDate,
    value: Option<f64>,
    published_at: Option<DateTime<Utc>>,
}

impl ProviderBatch {
    pub fn parse(feed: Feed, window: Window, body: &[u8], metadata: Option<&[u8]>) -> Result<Self> {
        if window.from > window.through {
            return Err(invalid("Provider request window is reversed."));
        }
        let raw = match feed {
            Feed::FredRrp => parse_fred(body, metadata)?,
            Feed::EcbEstr => parse_ecb(body)?,
            Feed::BisCreditRatio | Feed::BisCreditGap => parse_bis(feed, body)?,
            Feed::NyFedSofr | Feed::NyFedSofr99 | Feed::NyFedEffr | Feed::NyFedObfr => {
                parse_nyfed(feed, body)?
            }
            Feed::BoeBankRate | Feed::BoeSonia => parse_boe(feed, body)?,
            Feed::BlsCpi => parse_bls(feed, window, body)?,
            Feed::FdicChaseDeposits => pinned::parse_fdic(window, body)?,
            Feed::WorldBankUsBankCredit => pinned::parse_world_bank(window, body)?,
            Feed::CftcTreasuryNetShort => cftc::parse_treasury(body)?,
            Feed::ImfUsHouseholdDebt => imf::parse_household_debt(window, body)?,
        };
        Self::certify(feed, window, body, metadata, None, raw)
    }

    /// Check the fixed, untransformed FRED graph export and the corresponding series page.
    pub fn parse_fred_graph(window: Window, body: &[u8], metadata: &[u8]) -> Result<Self> {
        fred::fred_graph_request(window)?;
        let raw = fred::parse_graph(body, metadata)?;
        Self::certify(
            Feed::FredRrp,
            window,
            body,
            Some(metadata),
            Some(ResponseFormat::FredGraphCsv),
            raw,
        )
    }

    fn certify(
        feed: Feed,
        window: Window,
        body: &[u8],
        metadata: Option<&[u8]>,
        format: Option<ResponseFormat>,
        raw: Vec<RawObservation>,
    ) -> Result<Self> {
        if raw.is_empty() {
            return Err(invalid("The provider response contains no observations."));
        }
        let series = feed.contract().series();
        let mut rows = BTreeMap::new();
        for raw in raw {
            let row = Observation {
                provider: series.provider.clone(),
                series_key: series.series_key.clone(),
                period: raw.period,
                revision: 1,
                published_at: raw.published_at,
                unit: series.unit,
                value: raw.value.map(normalized_float),
            };
            row.validate_series(&series)?;
            if !(window.from..=window.through).contains(&row.period) {
                return Err(invalid(
                    "The provider returned an observation outside the request window.",
                ));
            }
            if rows.insert(row.period, row).is_some() {
                return Err(invalid(
                    "The provider returned a duplicate period for this series.",
                ));
            }
        }
        Ok(Self {
            feed,
            rows: rows.into_values().collect(),
            evidence: ResponseEvidence {
                response_sha256: sha256(body),
                metadata_sha256: metadata.map(sha256),
                request_window: window,
                format,
                hosted_retrieved_at: None,
            },
        })
    }
    pub fn with_hosted_receipt(
        mut self,
        retrieved_at: DateTime<Utc>,
        expected_sha256: &str,
    ) -> Result<Self> {
        if self.evidence.response_sha256 != expected_sha256 {
            return Err(invalid(
                "The hosted response does not match its published checksum.",
            ));
        }
        self.evidence.hosted_retrieved_at = Some(retrieved_at);
        Ok(self)
    }
}

fn parse_boe(feed: Feed, body: &[u8]) -> Result<Vec<RawObservation>> {
    let mut reader = csv::ReaderBuilder::new()
        .trim(csv::Trim::All)
        .from_reader(body);
    let headers = reader
        .headers()
        .map_err(|_| invalid("The Bank of England CSV could not be read."))?;
    if !headers.iter().eq(["DATE", feed.contract().series_key]) {
        return Err(invalid(
            "The Bank of England CSV returned a different series.",
        ));
    }
    reader
        .records()
        .map(|row| {
            let row = row.map_err(|_| invalid("A Bank of England CSV row could not be read."))?;
            let period = NaiveDate::parse_from_str(&row[0], "%d %b %Y")
                .map_err(|_| invalid("A Bank of England observation has an invalid date."))?;
            Ok(RawObservation {
                period,
                value: value(&row[1])?,
                published_at: None,
            })
        })
        .collect()
}

#[derive(Deserialize)]
struct BlsResponse {
    status: String,
    #[serde(rename = "Results")]
    results: BlsResults,
}

#[derive(Deserialize)]
struct BlsResults {
    series: Vec<BlsSeries>,
}

#[derive(Deserialize)]
struct BlsSeries {
    #[serde(rename = "seriesID")]
    series_id: String,
    data: Vec<BlsRow>,
}

#[derive(Deserialize)]
struct BlsRow {
    year: String,
    period: String,
    value: String,
}

fn parse_bls(feed: Feed, window: Window, body: &[u8]) -> Result<Vec<RawObservation>> {
    let response: BlsResponse = serde_json::from_slice(body)
        .map_err(|_| invalid("The Bureau of Labor Statistics response could not be read."))?;
    if response.status != "REQUEST_SUCCEEDED" {
        return Err(invalid(
            "The Bureau of Labor Statistics did not return the requested data.",
        ));
    }
    let [series] = response.results.series.as_slice() else {
        return Err(invalid(
            "The Bureau of Labor Statistics returned an unexpected number of series.",
        ));
    };
    if series.series_id != feed.contract().series_key {
        return Err(invalid(
            "The Bureau of Labor Statistics returned a different consumer price series.",
        ));
    }
    let mut rows = Vec::new();
    for row in &series.data {
        let period = bls_month_end(&row.year, &row.period).ok_or_else(|| {
            invalid("The consumer price response contains an invalid monthly period.")
        })?;
        if !(window.from.year()..=window.through.year()).contains(&period.year()) {
            return Err(invalid(
                "The consumer price response contains an unrequested year.",
            ));
        }
        // The API selects whole years. Only the requested dates enter the cache.
        if !(window.from..=window.through).contains(&period) {
            continue;
        }
        let measure = if row.value == "-" {
            None
        } else {
            Some(
                value(&row.value)?
                    .filter(|amount| *amount > 0.0)
                    .ok_or_else(|| {
                        invalid("A consumer price observation has an invalid index value.")
                    })?,
            )
        };
        rows.push(RawObservation {
            period,
            value: measure,
            published_at: None,
        });
    }
    Ok(rows)
}

fn bls_month_end(year: &str, month_code: &str) -> Option<NaiveDate> {
    let month = month_code.strip_prefix('M')?;
    if year.len() != 4 || month.len() != 2 {
        return None;
    }
    NaiveDate::from_ymd_opt(year.parse().ok()?, month.parse().ok()?, 1)?
        .checked_add_months(Months::new(1))?
        .pred_opt()
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct NyFedResponse {
    ref_rates: Vec<NyFedRate>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct NyFedRate {
    effective_date: NaiveDate,
    #[serde(rename = "type")]
    kind: String,
    percent_rate: f64,
    percent_percentile99: Option<f64>,
}

fn parse_nyfed(feed: Feed, body: &[u8]) -> Result<Vec<RawObservation>> {
    let expected = match feed {
        Feed::NyFedSofr | Feed::NyFedSofr99 => "SOFR",
        Feed::NyFedEffr => "EFFR",
        Feed::NyFedObfr => "OBFR",
        _ => return Err(invalid("Choose a New York Fed rate.")),
    };
    let response: NyFedResponse = serde_json::from_slice(body)
        .map_err(|_| invalid("The New York Fed rate response could not be read."))?;
    response
        .ref_rates
        .into_iter()
        .map(|row| {
            if row.kind != expected {
                return Err(invalid(
                    "The New York Fed response has a different rate identity.",
                ));
            }
            let value = if feed == Feed::NyFedSofr99 {
                row.percent_percentile99
                    .ok_or_else(|| invalid("The response is missing the 99th percentile rate."))?
            } else {
                row.percent_rate
            };
            Ok(RawObservation {
                period: row.effective_date,
                value: Some(value),
                published_at: None,
            })
        })
        .collect()
}

#[derive(Deserialize)]
struct FredMetadata {
    seriess: Vec<FredSeries>,
}

#[derive(Deserialize)]
struct FredSeries {
    id: String,
    frequency_short: String,
    units: String,
    seasonal_adjustment_short: String,
}

#[derive(Deserialize)]
struct FredObservations {
    units: String,
    output_type: u8,
    offset: usize,
    count: usize,
    observations: Vec<FredRow>,
}

#[derive(Deserialize)]
struct FredRow {
    date: NaiveDate,
    value: String,
}

fn parse_fred(body: &[u8], metadata: Option<&[u8]>) -> Result<Vec<RawObservation>> {
    let required = metadata.ok_or_else(|| invalid("FRED series metadata is required."))?;
    let metadata: FredMetadata = serde_json::from_slice(required)
        .map_err(|_| invalid("FRED series metadata could not be read."))?;
    match metadata.seriess.as_slice() {
        [series]
            if series.id == "RRPONTSYD"
                && series.frequency_short == "D"
                && series.units == "Billions of US Dollars"
                && series.seasonal_adjustment_short == "NSA" => {}
        _ => {
            return Err(invalid(
                "FRED metadata differs from the RRPONTSYD identity, cadence, units, or adjustment contract.",
            ));
        }
    }
    let payload: FredObservations = serde_json::from_slice(body)
        .map_err(|_| invalid("FRED observations could not be read."))?;
    if payload.units != "lin"
        || payload.output_type != 1
        || payload.offset != 0
        || payload.count != payload.observations.len()
    {
        return Err(invalid(
            "FRED returned transformed or incomplete observations.",
        ));
    }

    payload
        .observations
        .into_iter()
        .map(|row| {
            Ok(RawObservation {
                period: row.date,
                value: fred::repo_volume(&row.value)?,
                published_at: None,
            })
        })
        .collect()
}

#[derive(Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
struct EcbRow {
    key: String,
    freq: String,
    benchmark_item: String,
    data_type_est: String,
    time_period: NaiveDate,
    obs_value: String,
    obs_status: String,
    conf_status: String,
    unit_measure: String,
    unit_mult: i8,
}

fn parse_ecb(body: &[u8]) -> Result<Vec<RawObservation>> {
    csv_rows(body, "ECB", |row: EcbRow| {
        if (
            row.key.as_str(),
            row.freq.as_str(),
            row.benchmark_item.as_str(),
            row.data_type_est.as_str(),
        ) != ("EST.B.EU000A2X2A25.WT", "B", "EU000A2X2A25", "WT")
        {
            return Err(invalid(
                "ECB returned a different series identity or cadence.",
            ));
        }
        if row.unit_measure != "PC" || row.unit_mult != 0 {
            return Err(invalid(
                "ECB metadata differs from the percent unit contract.",
            ));
        }
        let value = public_value(&row.obs_value, &row.obs_status, &row.conf_status)?;
        Ok(RawObservation {
            period: row.time_period,
            value,
            published_at: None,
        })
    })
}

#[derive(Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
struct BisRow {
    structure: String,
    structure_id: String,
    action: String,
    freq: String,
    borrowers_cty: String,
    tc_borrowers: String,
    tc_lenders: String,
    cg_dtype: String,
    time_period: String,
    obs_value: String,
    collection: String,
    unit_measure: String,
    unit_mult: i8,
    obs_status: String,
    obs_conf: String,
}

fn parse_bis(feed: Feed, body: &[u8]) -> Result<Vec<RawObservation>> {
    let kind = if feed == Feed::BisCreditRatio {
        "A"
    } else {
        "C"
    };
    csv_rows(body, "BIS", |row: BisRow| {
        if (
            row.structure.as_str(),
            row.structure_id.as_str(),
            row.action.as_str(),
        ) != ("dataflow", "BIS:WS_CREDIT_GAP(1.0)", "I")
        {
            return Err(invalid(
                "BIS returned a different dataflow or response action.",
            ));
        }
        if (
            row.freq.as_str(),
            row.borrowers_cty.as_str(),
            row.tc_borrowers.as_str(),
            row.tc_lenders.as_str(),
            row.cg_dtype.as_str(),
        ) != ("Q", "US", "P", "A", kind)
        {
            return Err(invalid(
                "BIS returned a different series identity or cadence.",
            ));
        }
        if row.unit_measure != "770" || row.unit_mult != 0 || row.collection != "E" {
            return Err(invalid(
                "BIS metadata differs from the credit-to-GDP unit or period contract.",
            ));
        }
        let value = public_value(&row.obs_value, &row.obs_status, &row.obs_conf)?;
        let period =
            quarter_end(&row.time_period).ok_or_else(|| invalid("Invalid BIS quarter."))?;
        Ok(RawObservation {
            period,
            value,
            published_at: None,
        })
    })
}

fn csv_rows<T: DeserializeOwned>(
    body: &[u8],
    provider: &str,
    mut transform: impl FnMut(T) -> Result<RawObservation>,
) -> Result<Vec<RawObservation>> {
    let mut reader = csv::ReaderBuilder::new()
        .trim(csv::Trim::All)
        .from_reader(body);
    reader
        .deserialize()
        .map(|row| row.map_err(|_| invalid(format!("{provider} CSV structure could not be read."))))
        .map(|row| row.and_then(&mut transform))
        .collect()
}

fn public_value(cell: &str, status: &str, confidentiality: &str) -> Result<Option<f64>> {
    let value = value(cell)?;
    if confidentiality != "F" || !matches!((status, value), ("A", Some(_)) | ("M", None)) {
        return Err(invalid(
            "The provider returned a status or confidentiality code outside the certified contract.",
        ));
    }
    Ok(value)
}

fn value(cell: &str) -> Result<Option<f64>> {
    if cell.is_empty() || cell == "." {
        return Ok(None);
    }
    let value = cell
        .parse::<f64>()
        .map_err(|_| invalid("The provider returned an invalid numeric observation."))?;
    if !value.is_finite() {
        return Err(invalid(
            "The provider returned a non-finite numeric observation.",
        ));
    }
    Ok(Some(value))
}

fn quarter_end(period: &str) -> Option<NaiveDate> {
    let (year, quarter) = period.split_once("-Q")?;
    if year.len() != 4 || quarter.len() != 1 {
        return None;
    }
    let year: i32 = year.parse().ok()?;
    let quarter: u32 = quarter.parse().ok()?;
    let (following_year, following_month) = match quarter {
        1..=3 => (year, quarter * 3 + 1),
        4 => (year + 1, 1),
        _ => return None,
    };
    NaiveDate::from_ymd_opt(following_year, following_month, 1)?.pred_opt()
}
