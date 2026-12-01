use std::collections::BTreeMap;

use chrono::NaiveDate;
use serde::Deserialize;

use super::{Feed, RawObservation, Window, pinned::PublicRequest};
use crate::{Result, invalid};

pub(super) fn request(feed: Feed, window: Window) -> PublicRequest {
    PublicRequest {
        url: "https://data.financialresearch.gov/v1/series/full",
        parameters: [
            ("mnemonic", feed.contract().series_key.into()),
            ("start_date", window.from.to_string()),
            ("end_date", window.through.to_string()),
            ("remove_nulls", "false".into()),
        ]
        .into_iter()
        .collect(),
    }
}

#[derive(Deserialize)]
struct Series {
    metadata: Metadata,
    timeseries: Timeseries,
}

#[derive(Deserialize)]
struct Metadata {
    mnemonic: String,
    description: Description,
    unit: Unit,
    schedule: Schedule,
}

#[derive(Deserialize)]
struct Description {
    vintage: String,
    subsetting: String,
    subtype: String,
}

#[derive(Deserialize)]
struct Unit {
    name: String,
    magnitude: i8,
}

#[derive(Deserialize)]
struct Schedule {
    observation_frequency: String,
    observation_period: String,
    seasonal_adjustment: String,
}

#[derive(Deserialize)]
struct Timeseries {
    aggregation: Vec<(NaiveDate, Option<f64>)>,
    disclosure_edits: Vec<(NaiveDate, Option<f64>)>,
}

pub(super) fn parse(feed: Feed, window: Window, body: &[u8]) -> Result<Vec<RawObservation>> {
    let expected = feed.contract().series_key;
    let payload: BTreeMap<String, Series> = serde_json::from_slice(body)
        .map_err(|_| invalid("The OFR repo response could not be read."))?;
    let mut series = payload.into_iter();
    let Some((key, series_data)) = series.next() else {
        return Err(invalid("The OFR repo response contains no series."));
    };
    let Metadata {
        mnemonic,
        description,
        unit,
        schedule,
    } = series_data.metadata;
    let release = if expected.ends_with("-F") {
        "Final"
    } else {
        "Preliminary"
    };
    if series.next().is_some()
        || key != expected
        || mnemonic != expected
        || description.vintage != release
        || description.subsetting != "Tenor"
        || description.subtype != "Outstanding Volume"
        || unit.name != "USD"
        || unit.magnitude != 0
        || schedule.observation_frequency != "Daily"
        || schedule.observation_period != "Single Day"
        || schedule.seasonal_adjustment != "None"
    {
        return Err(invalid(
            "OFR returned a different repo series, release type, frequency or unit.",
        ));
    }

    let mut rows = BTreeMap::new();
    for (day, dollars) in series_data.timeseries.aggregation {
        if dollars.is_some_and(|value| !value.is_finite() || value < 0.0) {
            return Err(invalid(
                "An OFR repo amount must be a nonnegative dollar value.",
            ));
        }
        if rows.insert(day, dollars).is_some() {
            return Err(invalid("OFR returned a duplicate repo date."));
        }
    }

    // Disclosure markers can fall outside the requested window and can also
    // overlap the aggregate. The provider's mark takes precedence in this view.
    for (day, withheld) in series_data.timeseries.disclosure_edits {
        if withheld.is_some() {
            return Err(invalid(
                "An OFR disclosure marker must have a blank amount.",
            ));
        }
        if (window.from..=window.through).contains(&day) {
            rows.insert(day, None);
        }
    }
    Ok(rows
        .into_iter()
        .map(|(period, dollars)| RawObservation {
            period,
            value: dollars.map(|value| value / 1e9),
            published_at: None,
        })
        .collect())
}
