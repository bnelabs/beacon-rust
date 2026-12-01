//! Previously published estimates from BEA's quarterly GDP and GDI workbook.
mod workbook;

use crate::{Result, digest, invalid, sha256, valid_sha256};
use chrono::{DateTime, Datelike, NaiveDate, Utc};
use chrono_tz::America::New_York;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const WORKBOOK_URL: &str = "https://apps.bea.gov/national/xls/gdp-gdi-vintage-history.xlsx";
pub const SOURCE_URL: &str = "https://www.bea.gov/data/gdp/gross-domestic-product";
pub const TERMS_URL: &str = "https://www.bea.gov/about/policies-and-information/linking";
pub const MAX_WORKBOOK_BYTES: usize = 512 * 1024;
pub const MAX_JSON_BYTES: usize = 8 * 1024 * 1024;
const MAX_RELEASES: usize = 12_000;
const VERSION: u32 = 1;
const ADVANCE_2024: &str =
    "https://www.bea.gov/news/2024/gross-domestic-product-first-quarter-2024-advance-estimate";
const SECOND_2024: &str = "https://www.bea.gov/news/2024/gross-domestic-product-first-quarter-2024-second-estimate-and-corporate-profits";

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Stage {
    Advance,
    Second,
    Third,
    Initial,
    Preliminary,
    Final,
    Revised,
    Updated,
}

impl Stage {
    pub fn label(self) -> &'static str {
        match self {
            Self::Advance => "Advance",
            Self::Second => "Second",
            Self::Third => "Third",
            Self::Initial => "Initial",
            Self::Preliminary => "Preliminary",
            Self::Final => "Final",
            Self::Revised => "Revised",
            Self::Updated => "Updated",
        }
    }

    fn parse(value: &str) -> Result<Self> {
        use Stage::*;
        [
            Advance,
            Second,
            Third,
            Initial,
            Preliminary,
            Final,
            Revised,
            Updated,
        ]
        .into_iter()
        .find(|stage| stage.label() == value)
        .ok_or_else(|| invalid("A BEA release has an unrecognized estimate stage."))
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Note {
    IncomeUnavailable,
    IncomeGrowthUnavailable,
    OutputUnchanged,
    OutputUnchangedAndIncomeGrowthUnavailable,
}

impl Note {
    pub fn label(self) -> &'static str {
        match self {
            Self::IncomeUnavailable => "BEA did not publish income.",
            Self::IncomeGrowthUnavailable => "BEA did not publish income growth.",
            Self::OutputUnchanged => "BEA did not open GDP for revision in this release.",
            Self::OutputUnchangedAndIncomeGrowthUnavailable => {
                "BEA did not revise GDP or publish income growth."
            }
        }
    }
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Release {
    pub quarter: String,
    pub released_on: NaiveDate,
    pub stage: Stage,
    pub gdp_usd_billions: f64,
    pub gdi_usd_billions: Option<f64>,
    pub real_gdp_growth_annualized_pct: f64,
    pub real_gdi_growth_annualized_pct: Option<f64>,
    pub note: Option<Note>,
}

fn quarter_number(value: &str) -> Result<i32> {
    if let [a, b, c, d, b'Q', digit @ b'1'..=b'4'] = *value.as_bytes()
        && [a, b, c, d].iter().all(u8::is_ascii_digit)
        && let Ok(year @ 1900..=2499) = value[..4].parse::<i32>()
    {
        return Ok(year * 4 + i32::from(digit - b'1'));
    }
    Err(invalid("Use a quarter such as 2024Q1."))
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Clock {
    Public,
    Local,
}

impl Release {
    fn key(&self) -> (&str, NaiveDate) {
        (&self.quarter, self.released_on)
    }

    fn validate(&self, updated_on: NaiveDate) -> Result<()> {
        let next = quarter_number(&self.quarter)? + 1;
        let next_quarter =
            NaiveDate::from_ymd_opt(next / 4, (next % 4) as u32 * 3 + 1, 1).expect("valid quarter");
        let positive = |value: f64| value.is_finite() && value > 0.0;
        let growth = |value: f64| value.is_finite() && value >= -100.0;
        use Note::*;
        let expected_income = match self.note {
            Some(IncomeUnavailable) => (false, false),
            Some(IncomeGrowthUnavailable | OutputUnchangedAndIncomeGrowthUnavailable) => {
                (true, false)
            }
            _ => (true, true),
        };
        if !(1900..=2500).contains(&updated_on.year())
            || self.released_on < next_quarter
            || self.released_on > updated_on
            || !positive(self.gdp_usd_billions)
            || !self.gdi_usd_billions.is_none_or(positive)
            || !growth(self.real_gdp_growth_annualized_pct)
            || !self.real_gdi_growth_annualized_pct.is_none_or(growth)
            || (
                self.gdi_usd_billions.is_some(),
                self.real_gdi_growth_annualized_pct.is_some(),
            ) != expected_income
        {
            return Err(invalid(
                "A BEA release has inconsistent dates, figures or notes.",
            ));
        }
        Ok(())
    }

    fn announcement(&self) -> Option<&'static str> {
        if self.quarter != "2024Q1" || self.released_on.year() != 2024 {
            return None;
        }
        match (self.released_on.month(), self.released_on.day(), self.stage) {
            (4, 25, Stage::Advance) if self.real_gdp_growth_annualized_pct == 1.6 => {
                Some(ADVANCE_2024)
            }
            (5, 30, Stage::Second) if self.real_gdp_growth_annualized_pct == 1.3 => {
                Some(SECOND_2024)
            }
            _ => None,
        }
    }

    /// Date-only releases become available at the next midnight in New York.
    fn publication(&self) -> (DateTime<Utc>, Option<&'static str>) {
        let source = self.announcement();
        let local = if source.is_some() {
            self.released_on.and_hms_opt(8, 30, 0)
        } else {
            self.released_on
                .succ_opt()
                .and_then(|date| date.and_hms_opt(0, 0, 0))
        };
        let public_by = local
            .and_then(|time| time.and_local_timezone(New_York).single())
            .expect("validated BEA date with an unambiguous local time")
            .to_utc();
        (public_by, source)
    }
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Workbook {
    schema_version: u32,
    pub source_sha256: String,
    pub read_at: DateTime<Utc>,
    pub updated_on: NaiveDate,
    pub releases: Vec<Release>,
    pub content_sha256: String,
}

impl Workbook {
    pub fn parse(bytes: &[u8], read_at: DateTime<Utc>) -> Result<Self> {
        let (updated_on, releases) = workbook::read(bytes)?;
        let mut workbook = Self {
            schema_version: VERSION,
            source_sha256: sha256(bytes),
            read_at,
            updated_on,
            releases,
            content_sha256: String::new(),
        };
        workbook.content_sha256 = workbook.checksum()?;
        workbook.verify()?;
        Ok(workbook)
    }

    pub fn from_json(bytes: &[u8]) -> Result<Self> {
        if bytes.len() > MAX_JSON_BYTES {
            return Err(invalid("The BEA file is too large."));
        }
        let workbook: Self = serde_json::from_slice(bytes)?;
        workbook.verify()?;
        Ok(workbook)
    }

    fn checksum(&self) -> Result<String> {
        digest(&(
            self.schema_version,
            &self.source_sha256,
            self.read_at,
            self.updated_on,
            &self.releases,
        ))
    }

    fn verify(&self) -> Result<()> {
        if self.schema_version != VERSION
            || !valid_sha256(&self.source_sha256)
            || self.updated_on > self.read_at.with_timezone(&New_York).date_naive()
            || self.releases.is_empty()
            || self.releases.len() > MAX_RELEASES
            || self
                .releases
                .windows(2)
                .any(|pair| pair[0].key() >= pair[1].key())
            || self.content_sha256 != self.checksum()?
        {
            return Err(invalid(
                "The BEA workbook copy failed its format or checksum check.",
            ));
        }
        for release in &self.releases {
            release.validate(self.updated_on)?;
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Recorded {
    pub release: Release,
    pub first_seen_at: DateTime<Utc>,
    pub workbook_read_at: DateTime<Utc>,
    pub workbook_updated_on: NaiveDate,
    pub source_sha256: String,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Archive {
    schema_version: u32,
    pub content_sha256: String,
    releases: Vec<Recorded>,
}

impl Default for Archive {
    fn default() -> Self {
        Self {
            schema_version: VERSION,
            content_sha256: digest(&Vec::<Recorded>::new()).expect("an empty archive serializes"),
            releases: Vec::new(),
        }
    }
}

impl Archive {
    pub fn is_empty(&self) -> bool {
        self.releases.is_empty()
    }

    pub fn len(&self) -> usize {
        self.releases.len()
    }

    pub fn verify(&self) -> Result<()> {
        if self.schema_version != VERSION
            || self.releases.len() > MAX_RELEASES
            || self.content_sha256 != digest(&self.releases)?
            || self
                .releases
                .windows(2)
                .any(|pair| pair[0].release.key() >= pair[1].release.key())
        {
            return Err(invalid(
                "The BEA archive version, ordering or checksum differs.",
            ));
        }
        for entry in &self.releases {
            entry.release.validate(entry.workbook_updated_on)?;
            if entry.first_seen_at < entry.workbook_read_at
                || entry.workbook_updated_on
                    > entry.workbook_read_at.with_timezone(&New_York).date_naive()
                || !valid_sha256(&entry.source_sha256)
            {
                return Err(invalid("A BEA workbook receipt is inconsistent."));
            }
        }
        Ok(())
    }

    pub fn accept(&mut self, workbook: Workbook, received_at: DateTime<Utc>) -> Result<usize> {
        self.verify()?;
        workbook.verify()?;
        if received_at < workbook.read_at {
            return Err(invalid(
                "The local receipt precedes the workbook read time.",
            ));
        }
        let mut records: BTreeMap<_, _> = self
            .releases
            .iter()
            .cloned()
            .map(|row| ((row.release.quarter.clone(), row.release.released_on), row))
            .collect();
        for release in workbook.releases {
            let key = (release.quarter.clone(), release.released_on);
            if let Some(previous) = records.get(&key) {
                if previous.release != release {
                    return Err(invalid(format!(
                        "The BEA copy changes the saved {} release dated {}. The existing history is preserved.",
                        key.0, key.1
                    )));
                }
            } else {
                records.insert(
                    key,
                    Recorded {
                        release,
                        first_seen_at: received_at,
                        workbook_read_at: workbook.read_at,
                        workbook_updated_on: workbook.updated_on,
                        source_sha256: workbook.source_sha256.clone(),
                    },
                );
            }
        }
        if records.len() > MAX_RELEASES {
            return Err(invalid(
                "The BEA archive exceeds the supported release count.",
            ));
        }
        let added = records.len() - self.releases.len();
        if added > 0 {
            let releases: Vec<_> = records.into_values().collect();
            self.content_sha256 = digest(&releases)?;
            self.releases = releases;
        }
        Ok(added)
    }

    /// Show every visible estimate for one quarter, or the latest known estimate per quarter.
    pub fn as_of(
        &self,
        cutoff: DateTime<Utc>,
        clock: Clock,
        quarter: Option<&str>,
    ) -> Result<View> {
        self.verify()?;
        if let Some(quarter) = quarter {
            quarter_number(quarter)?;
        }
        let mut releases = Vec::<KnownRelease>::new();
        for entry in self.releases.iter().rev() {
            if quarter.is_some_and(|wanted| wanted != entry.release.quarter)
                || (quarter.is_none()
                    && releases.last().is_some_and(|latest| {
                        latest.release.release.quarter == entry.release.quarter
                    }))
            {
                continue;
            }
            let (public_by, announcement_url) = entry.release.publication();
            let visible_at = match clock {
                Clock::Public => public_by,
                Clock::Local => entry.first_seen_at,
            };
            if visible_at <= cutoff {
                releases.push(KnownRelease {
                    release: entry.clone(),
                    public_by,
                    announcement_url,
                });
            }
        }
        let input_sha256 = digest(&(VERSION, clock, cutoff, quarter, &releases))?;
        Ok(View {
            schema_version: VERSION,
            provider: "US Bureau of Economic Analysis",
            source_url: SOURCE_URL,
            terms_url: TERMS_URL,
            cutoff,
            clock,
            quarter: quarter.map(str::to_owned),
            releases,
            input_sha256,
        })
    }
}

#[derive(Clone, Serialize)]
pub struct View {
    pub schema_version: u32,
    pub provider: &'static str,
    pub source_url: &'static str,
    pub terms_url: &'static str,
    pub cutoff: DateTime<Utc>,
    pub clock: Clock,
    pub quarter: Option<String>,
    pub releases: Vec<KnownRelease>,
    pub input_sha256: String,
}

impl View {
    pub fn csv(&self) -> Result<String> {
        let csv_error = |_| invalid("Could not write the BEA view as CSV.");
        let mut writer = csv::Writer::from_writer(Vec::new());
        writer
            .write_record([
                "quarter",
                "released_on",
                "stage",
                "gdp_usd_billions",
                "gdi_usd_billions",
                "real_gdp_growth_annualized_pct",
                "real_gdi_growth_annualized_pct",
                "release_note",
                "public_by",
                "announcement_url",
                "first_seen_at",
                "workbook_read_at",
                "workbook_updated_on",
                "source_sha256",
                "cutoff",
                "clock",
                "input_sha256",
            ])
            .map_err(csv_error)?;
        for entry in &self.releases {
            let receipt = &entry.release;
            let release = &receipt.release;
            writer
                .serialize((
                    (
                        &release.quarter,
                        release.released_on,
                        release.stage,
                        release.gdp_usd_billions,
                        release.gdi_usd_billions,
                        release.real_gdp_growth_annualized_pct,
                        release.real_gdi_growth_annualized_pct,
                        release.note.map(Note::label),
                    ),
                    (
                        entry.public_by,
                        entry.announcement_url,
                        receipt.first_seen_at,
                        receipt.workbook_read_at,
                        receipt.workbook_updated_on,
                        &receipt.source_sha256,
                        self.cutoff,
                        self.clock,
                        &self.input_sha256,
                    ),
                ))
                .map_err(csv_error)?;
        }
        let bytes = writer
            .into_inner()
            .map_err(|_| invalid("Could not finish the BEA CSV."))?;
        String::from_utf8(bytes).map_err(|_| invalid("The BEA CSV contains invalid text."))
    }
}

#[derive(Clone, Serialize)]
pub struct KnownRelease {
    #[serde(flatten)]
    pub release: Recorded,
    pub public_by: DateTime<Utc>,
    pub announcement_url: Option<&'static str>,
}

#[cfg(test)]
mod tests;
