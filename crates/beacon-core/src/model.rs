use std::collections::BTreeSet;
use std::fmt;

use chrono::{DateTime, Datelike, NaiveDate, Utc};
use serde::{Deserialize, Serialize};

use crate::{Result, invalid};

pub(crate) const INPUT_VERSION: u32 = 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DataKind {
    Synthetic,
    Reported,
    Estimated,
}

impl fmt::Display for DataKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Synthetic => "Synthetic",
            Self::Reported => "Reported",
            Self::Estimated => "Estimated",
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Unit {
    Percent,
    PercentOfGdp,
    UsdBillions,
    PercentagePoints,
    BasisPoints,
    Ratio,
    Index,
    #[serde(rename = "index_1982_84")]
    Index1982To1984,
    Count,
    Contracts,
    #[serde(rename = "USD")]
    Usd,
    #[serde(rename = "EUR")]
    Eur,
    #[serde(rename = "GBP")]
    Gbp,
    #[serde(rename = "JPY")]
    Jpy,
    #[serde(rename = "CHF")]
    Chf,
    #[serde(rename = "TRY")]
    Try,
    #[serde(rename = "CAD")]
    Cad,
    #[serde(rename = "AUD")]
    Aud,
}

impl Unit {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Percent => "percent",
            Self::PercentOfGdp => "percent_of_gdp",
            Self::UsdBillions => "usd_billions",
            Self::PercentagePoints => "percentage_points",
            Self::BasisPoints => "basis_points",
            Self::Ratio => "ratio",
            Self::Index => "index",
            Self::Index1982To1984 => "index_1982_84",
            Self::Count => "count",
            Self::Contracts => "contracts",
            Self::Usd => "USD",
            Self::Eur => "EUR",
            Self::Gbp => "GBP",
            Self::Jpy => "JPY",
            Self::Chf => "CHF",
            Self::Try => "TRY",
            Self::Cad => "CAD",
            Self::Aud => "AUD",
        }
    }

    pub(crate) fn is_currency(self) -> bool {
        matches!(
            self,
            Self::Usd
                | Self::Eur
                | Self::Gbp
                | Self::Jpy
                | Self::Chf
                | Self::Try
                | Self::Cad
                | Self::Aud
        )
    }
}

impl fmt::Display for Unit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Cadence {
    Daily,
    Monthly,
    Quarterly,
    Annual,
    Irregular,
}

impl Cadence {
    pub(crate) fn permits(self, period: NaiveDate) -> bool {
        let is_month_end = period
            .succ_opt()
            .is_some_and(|next| next.month() != period.month());
        match self {
            Self::Daily | Self::Irregular => true,
            Self::Monthly => is_month_end,
            Self::Quarterly => is_month_end && period.month().is_multiple_of(3),
            Self::Annual => period.month() == 12 && period.day() == 31,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Orientation {
    DebtorToCreditor,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    pub schema_version: u32,
    pub dataset_id: String,
    pub title: String,
    pub data_kind: DataKind,
    pub series: Vec<Series>,
    pub network: Network,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Series {
    pub provider: String,
    pub series_key: String,
    pub unit: Unit,
    pub cadence: Cadence,
    pub source: String,
    pub terms: String,
}

impl Series {
    pub(crate) fn key(&self) -> (&str, &str) {
        (&self.provider, &self.series_key)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Network {
    pub provider: String,
    pub network_key: String,
    pub unit: Unit,
    pub orientation: Orientation,
    pub institutions: Vec<String>,
    pub source: String,
    pub terms: String,
}

impl Manifest {
    pub(crate) fn normalize(&mut self) -> Result<()> {
        if self.schema_version != INPUT_VERSION {
            return Err(invalid(format!(
                "Unsupported manifest schema version {}. Expected {INPUT_VERSION}.",
                self.schema_version
            )));
        }
        validate_id("Dataset ID", &self.dataset_id)?;
        validate_text("Dataset title", &self.title)?;
        self.series.sort_unstable_by(|a, b| a.key().cmp(&b.key()));
        if self
            .series
            .windows(2)
            .any(|rows| rows[0].key() == rows[1].key())
        {
            return Err(invalid(
                "The manifest declares the same provider and series key twice.",
            ));
        }
        for series in &self.series {
            validate_id("Series provider", &series.provider)?;
            validate_id("Series key", &series.series_key)?;
            validate_text("Series source", &series.source)?;
            validate_text("Series terms", &series.terms)?;
        }
        let network = &mut self.network;
        validate_id("Network provider", &network.provider)?;
        validate_id("Network key", &network.network_key)?;
        validate_text("Network source", &network.source)?;
        validate_text("Network terms", &network.terms)?;
        if !network.unit.is_currency() {
            return Err(invalid(
                "The network unit must be a supported currency in whole units.",
            ));
        }
        network.institutions.sort_unstable();
        if network.institutions.is_empty() {
            return Err(invalid("Declare at least one network institution."));
        }
        if network
            .institutions
            .windows(2)
            .any(|pair| pair[0] == pair[1])
        {
            return Err(invalid("A network institution is declared twice."));
        }
        for id in &network.institutions {
            validate_id("Institution ID", id)?;
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Observation {
    pub provider: String,
    pub series_key: String,
    pub period: NaiveDate,
    pub revision: u32,
    pub published_at: Option<DateTime<Utc>>,
    pub unit: Unit,
    pub value: Option<f64>,
}

impl Observation {
    pub(crate) fn key(&self) -> (&str, &str, NaiveDate) {
        (&self.provider, &self.series_key, self.period)
    }

    pub(crate) fn validate(&self, manifest: &Manifest) -> Result<()> {
        let key = (self.provider.as_str(), self.series_key.as_str());
        let series = manifest
            .series
            .binary_search_by(|series| series.key().cmp(&key))
            .map(|index| &manifest.series[index])
            .map_err(|_| {
                invalid(format!(
                    "Undeclared observation series {}/{}.",
                    key.0, key.1
                ))
            })?;
        self.validate_series(series)
    }

    pub(crate) fn validate_series(&self, series: &Series) -> Result<()> {
        let key = (self.provider.as_str(), self.series_key.as_str());
        if key != series.key() {
            return Err(invalid("Observation does not match the declared series."));
        }
        if series.unit != self.unit {
            return Err(invalid(format!(
                "Unit for {}/{} is {}. Expected {}.",
                key.0, key.1, self.unit, series.unit
            )));
        }
        if !series.cadence.permits(self.period) {
            return Err(invalid(format!(
                "Period {} does not match the {:?} cadence for {}/{}.",
                self.period, series.cadence, key.0, key.1
            )));
        }
        if self.value.is_some_and(|value| !value.is_finite()) {
            return Err(invalid("Observation values must be finite or blank."));
        }
        validate_dates(self.period, self.revision, self.published_at)
    }

    pub(crate) fn known_at(&self, first_seen: DateTime<Utc>, cutoff: DateTime<Utc>) -> bool {
        first_seen <= cutoff
            && self.published_at.is_none_or(|at| at <= cutoff)
            && self.period <= cutoff.date_naive()
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NetworkEdition {
    pub period: NaiveDate,
    pub revision: u32,
    pub published_at: Option<DateTime<Utc>>,
    pub endowments: Vec<Endowment>,
    pub liabilities: Vec<Liability>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Endowment {
    pub institution: String,
    pub amount: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Liability {
    pub debtor: String,
    pub creditor: String,
    pub amount: f64,
}

impl NetworkEdition {
    pub(crate) fn key(&self) -> (NaiveDate, u32) {
        (self.period, self.revision)
    }

    pub(crate) fn normalize(&mut self) {
        self.endowments
            .sort_unstable_by(|a, b| a.institution.cmp(&b.institution));
        self.liabilities
            .sort_unstable_by(|a, b| a.key().cmp(&b.key()));
    }

    pub(crate) fn validate(&self, network: &Network) -> Result<()> {
        validate_dates(self.period, self.revision, self.published_at)?;
        let mut endowments = BTreeSet::new();
        for endowment in &self.endowments {
            if network
                .institutions
                .binary_search(&endowment.institution)
                .is_err()
            {
                return Err(invalid(format!(
                    "Undeclared institution {}.",
                    endowment.institution
                )));
            }
            if !endowments.insert(&endowment.institution) {
                return Err(invalid(format!(
                    "Duplicate endowment for {}.",
                    endowment.institution
                )));
            }
            validate_amount("Endowment", endowment.amount)?;
        }
        for institution in &network.institutions {
            if !endowments.contains(institution) {
                return Err(invalid(format!(
                    "Missing endowment for {institution} in network period {} revision {}.",
                    self.period, self.revision
                )));
            }
        }
        let mut edges = BTreeSet::new();
        for edge in &self.liabilities {
            if edge.debtor == edge.creditor {
                return Err(invalid(format!("Self-liability for {}.", edge.debtor)));
            }
            for institution in [&edge.debtor, &edge.creditor] {
                if network.institutions.binary_search(institution).is_err() {
                    return Err(invalid(format!("Undeclared institution {institution}.")));
                }
            }
            if !edges.insert(edge.key()) {
                return Err(invalid(format!(
                    "Duplicate liability {} → {}.",
                    edge.debtor, edge.creditor
                )));
            }
            validate_amount("Liability", edge.amount)?;
        }
        Ok(())
    }
}

impl Liability {
    pub(crate) fn key(&self) -> (&str, &str) {
        (&self.debtor, &self.creditor)
    }
}

pub(crate) fn validate_amount(field: &str, amount: f64) -> Result<()> {
    if !amount.is_finite() || amount < 0.0 {
        return Err(invalid(format!("{field} must be finite and nonnegative.")));
    }
    Ok(())
}

fn validate_dates(
    period: NaiveDate,
    revision: u32,
    published: Option<DateTime<Utc>>,
) -> Result<()> {
    if revision == 0 {
        return Err(invalid("Revision numbers must be positive."));
    }
    if published.is_some_and(|instant| instant.date_naive() < period) {
        return Err(invalid(
            "Provider publication date precedes the period date (UTC).",
        ));
    }
    Ok(())
}

pub(crate) fn validate_id(field: &str, value: &str) -> Result<()> {
    let mut bytes = value.bytes();
    if !bytes.next().is_some_and(|c| c.is_ascii_alphanumeric())
        || !bytes.all(|c| c.is_ascii_alphanumeric() || b"._-:/@+".contains(&c))
        || value.len() > 160
    {
        return Err(invalid(format!("{field} is invalid: {value:?}.")));
    }
    Ok(())
}

pub(crate) fn validate_text(field: &str, value: &str) -> Result<()> {
    if value.trim().is_empty() || value.chars().any(char::is_control) {
        return Err(invalid(format!(
            "{field} must be nonblank, single-line text."
        )));
    }
    Ok(())
}
