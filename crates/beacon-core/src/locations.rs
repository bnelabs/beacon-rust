use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::model::{validate_id, validate_text};
use crate::{Result, invalid};

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Locations {
    pub schema_version: u32,
    pub applies_to: String,
    pub available_at: DateTime<Utc>,
    pub source: String,
    pub institutions: Vec<Location>,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Location {
    pub institution: String,
    pub country: String,
    pub latitude: f64,
    pub longitude: f64,
}

impl Locations {
    pub fn parse(bytes: &[u8]) -> Result<Self> {
        let mut locations: Self = serde_json::from_slice(bytes)?;
        if locations.schema_version != 1 || locations.institutions.is_empty() {
            return Err(invalid(
                "Supply a version 1 location file with at least one institution.",
            ));
        }
        validate_id("Location scope", &locations.applies_to)?;
        validate_text("Location source", &locations.source)?;
        locations
            .institutions
            .sort_unstable_by(|a, b| a.institution.cmp(&b.institution));
        if locations
            .institutions
            .windows(2)
            .any(|rows| rows[0].institution == rows[1].institution)
        {
            return Err(invalid("Declare at most one location per institution."));
        }
        for row in &locations.institutions {
            validate_id("Institution ID", &row.institution)?;
            if row.country.len() != 3
                || !row
                    .country
                    .bytes()
                    .all(|letter| letter.is_ascii_uppercase())
                || !(-90.0..=90.0).contains(&row.latitude)
                || !(-180.0..=180.0).contains(&row.longitude)
            {
                return Err(invalid(format!(
                    "{} needs a three-letter country code and valid latitude and longitude.",
                    row.institution
                )));
            }
        }
        Ok(locations)
    }

    pub fn matches(&self, scope: &str, cutoff: DateTime<Utc>) -> bool {
        self.applies_to == scope && self.available_at <= cutoff
    }
}
