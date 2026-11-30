use std::collections::BTreeSet;
use std::fmt;

use chrono::NaiveDate;
use serde::{Deserialize, Deserializer, de};

use super::{RawObservation, Window, pinned::PublicRequest};
use crate::{Result, invalid};

pub(in crate::monitoring) fn household_debt_request() -> PublicRequest {
    PublicRequest {
        url: "https://www.imf.org/external/datamapper/api/v2/HH_ALL",
        parameters: Default::default(),
    }
}

#[derive(Deserialize)]
struct ImfResponse {
    indicators: ImfIndicator,
    values: ImfValues,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ImfIndicator {
    #[serde(rename = "HH_ALL")]
    household: ImfMetadata,
}

#[derive(Deserialize)]
struct ImfMetadata {
    label: String,
    source: String,
    unit: String,
    dataset: String,
    #[serde(rename = "projection-year")]
    last_reference_year: i32,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ImfValues {
    #[serde(rename = "HH_ALL")]
    household: ImfCountries,
}

#[derive(Deserialize)]
struct ImfCountries {
    #[serde(rename = "USA", deserialize_with = "reported_years")]
    usa: Vec<(String, Option<f64>)>,
}

fn reported_years<'de, D>(
    deserializer: D,
) -> std::result::Result<Vec<(String, Option<f64>)>, D::Error>
where
    D: Deserializer<'de>,
{
    struct ReadYears;

    impl<'de> de::Visitor<'de> for ReadYears {
        type Value = Vec<(String, Option<f64>)>;

        fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
            formatter.write_str("a map of unique years and debt ratios")
        }

        fn visit_map<A: de::MapAccess<'de>>(
            self,
            mut map: A,
        ) -> std::result::Result<Self::Value, A::Error> {
            let mut years = BTreeSet::new();
            let mut rows = Vec::new();
            while let Some((year, ratio)) = map.next_entry::<String, Option<f64>>()? {
                if !years.insert(year.clone()) {
                    return Err(de::Error::custom("The IMF reported a year twice."));
                }
                rows.push((year, ratio));
            }
            Ok(rows)
        }
    }

    deserializer.deserialize_map(ReadYears)
}

pub(super) fn parse_household_debt(window: Window, body: &[u8]) -> Result<Vec<RawObservation>> {
    let response: ImfResponse = serde_json::from_slice(body).map_err(|error| {
        invalid(format!(
            "The IMF household-debt response could not be read. {error}"
        ))
    })?;
    let meta = response.indicators.household;
    if meta.dataset != "GDD"
        || meta.label != "Household debt, all instruments"
        || meta.unit != "Percent of GDP"
        || !meta.source.starts_with("Global Debt Database (")
        || !meta.source.ends_with(')')
        || !(1950..=2100).contains(&meta.last_reference_year)
    {
        return Err(invalid(
            "The IMF returned a different debt indicator, unit or projection boundary.",
        ));
    }
    let mut observations = Vec::new();
    for (key, value) in response.values.household.usa {
        let year = key
            .parse::<i32>()
            .ok()
            .filter(|year| key.len() == 4 && (1950..=2100).contains(year))
            .ok_or_else(|| invalid("The IMF returned an invalid household-debt year."))?;
        let period = NaiveDate::from_ymd_opt(year, 12, 31).expect("validated year");
        // The GDD chart includes the boundary year as its latest historical period.
        if !(window.from..=window.through).contains(&period) || year > meta.last_reference_year {
            continue;
        }
        if value.is_some_and(|ratio| !ratio.is_finite() || ratio < 0.0) {
            return Err(invalid("The IMF household-debt ratio must be nonnegative."));
        }
        observations.push(RawObservation {
            period,
            value,
            published_at: None,
        });
    }
    Ok(observations)
}
