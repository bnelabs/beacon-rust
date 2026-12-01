use std::collections::{BTreeMap, BTreeSet};

use chrono::{DateTime, Datelike, NaiveDate, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use url::{Host, Url};

use crate::ingest::normalized_float;
use crate::model::{Cadence, Observation, Series, Unit, validate_id, validate_text};
use crate::monitoring::{Freshness, Health};
use crate::{Result, digest, invalid, sha256, valid_sha256};

pub const MAX_BYTES: usize = 2 * 1024 * 1024;
const MAX_ROWS: usize = 20_000;
const MAX_VINTAGES: usize = 50_000;
const POLICY: &str = "beacon-custom-source-v1";
const TREASURY_PAGE: &str =
    "https://fiscaldata.treasury.gov/datasets/average-interest-rates-treasury-securities/";
const TREASURY_ENDPOINT: &str = "https://api.fiscaldata.treasury.gov/services/api/fiscal_service/v2/accounting/od/avg_interest_rates?fields=record_date,security_desc,avg_interest_rate_amt&filter=security_desc:eq:Treasury%20Bills,record_date:gte:2024-01-01&sort=record_date&page%5Bsize%5D=1000";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Format {
    Csv,
    Json,
}

impl Format {
    pub fn media_type(self) -> &'static str {
        match self {
            Self::Csv => "text/csv",
            Self::Json => "application/json",
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FieldMatch {
    pub field: String,
    pub value: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Source {
    pub schema_version: u32,
    pub id: String,
    pub title: String,
    pub provider: String,
    pub series_key: String,
    pub endpoint: String,
    pub source_page: String,
    pub unit: Unit,
    pub cadence: Cadence,
    pub fresh_days: u16,
    pub format: Format,
    #[serde(default)]
    pub rows_path: String,
    pub period_field: String,
    pub value_field: String,
    #[serde(default)]
    pub published_field: String,
    #[serde(default)]
    pub select: FieldMatch,
    #[serde(default)]
    pub unit_check: FieldMatch,
}

impl Default for Source {
    fn default() -> Self {
        Self {
            schema_version: 1,
            id: String::new(),
            title: String::new(),
            provider: String::new(),
            series_key: String::new(),
            endpoint: String::new(),
            source_page: String::new(),
            unit: Unit::Percent,
            cadence: Cadence::Monthly,
            fresh_days: 60,
            format: Format::Json,
            rows_path: "/data".into(),
            period_field: "date".into(),
            value_field: "value".into(),
            published_field: String::new(),
            select: FieldMatch::default(),
            unit_check: FieldMatch::default(),
        }
    }
}

impl Source {
    pub fn treasury() -> Self {
        Self {
            id: "treasury-bills-average-rate".into(),
            title: "US Treasury bills average interest rate".into(),
            provider: "US-Treasury".into(),
            series_key: "FiscalData/avg_interest_rates/Treasury_Bills".into(),
            endpoint: TREASURY_ENDPOINT.into(),
            source_page: TREASURY_PAGE.into(),
            period_field: "record_date".into(),
            value_field: "avg_interest_rate_amt".into(),
            select: FieldMatch {
                field: "security_desc".into(),
                value: "Treasury Bills".into(),
            },
            ..Self::default()
        }
    }

    pub fn endpoint(&self) -> Result<Url> {
        if self.schema_version != 1 {
            return Err(invalid("Unknown source settings version."));
        }
        for (label, id) in [
            ("Source ID", &self.id),
            ("Provider ID", &self.provider),
            ("Series key", &self.series_key),
        ] {
            validate_id(label, id)?;
        }
        short_text("Source name", &self.title)?;
        if !self.source_page.is_empty() {
            https_url(&self.source_page)?;
        }
        short_text("Date field", &self.period_field)?;
        short_text("Value field", &self.value_field)?;
        if self.period_field == self.value_field
            || [self.period_field.as_str(), self.value_field.as_str()]
                .contains(&self.published_field.as_str())
        {
            return Err(invalid(
                "Choose different date, value and publication fields.",
            ));
        }
        if !self.published_field.is_empty() {
            short_text("Publication field", &self.published_field)?;
        }
        for rule in [&self.select, &self.unit_check] {
            if !rule.field.is_empty() || !rule.value.is_empty() {
                short_text("Exact match field", &rule.field)?;
                short_text("Exact match value", &rule.value)?;
            }
        }
        if self.fresh_days == 0
            || self.fresh_days > 3660
            || self.rows_path.len() > 240
            || (!self.rows_path.is_empty()
                && (self.format == Format::Csv || !self.rows_path.starts_with('/')))
        {
            return Err(invalid(
                "Use a freshness limit of 1–3660 days and leave the JSON rows path empty or start it with /.",
            ));
        }
        https_url(&self.endpoint)
    }

    fn series(&self) -> Series {
        Series {
            provider: self.provider.clone(),
            series_key: self.series_key.clone(),
            unit: self.unit,
            cadence: self.cadence,
            source: self.endpoint.clone(),
            terms: self.source_page.clone(),
        }
    }
}

fn short_text(label: &str, value: &str) -> Result<()> {
    if value.len() > 240 {
        return Err(invalid(format!("{label} is longer than 240 bytes.")));
    }
    validate_text(label, value)
}

fn https_url(raw: &str) -> Result<Url> {
    let url = Url::parse(raw).map_err(|_| invalid("Enter a complete HTTPS address."))?;
    let public_name = matches!(url.host(), Some(Host::Domain(host))
        if host.trim_end_matches('.').contains('.')
            && ![".local", ".localhost", ".internal", ".test", ".invalid", ".onion", ".lan", ".home.arpa"]
                .iter().any(|suffix| host.trim_end_matches('.').ends_with(suffix)));
    if raw.len() > 2048
        || raw.chars().any(char::is_control)
        || url.scheme() != "https"
        || !public_name
        || url.port() == Some(0)
        || !url.username().is_empty()
        || url.password().is_some()
        || url.fragment().is_some()
    {
        return Err(invalid(
            "Use an HTTPS address with a public host and no sign-in details or fragment.",
        ));
    }
    if url.query_pairs().any(|(key, _)| {
        let key: String = key
            .chars()
            .filter(char::is_ascii_alphanumeric)
            .flat_map(char::to_lowercase)
            .collect();
        [
            "key",
            "apikey",
            "xapikey",
            "token",
            "accesstoken",
            "authtoken",
            "authorization",
            "password",
            "signature",
            "sig",
            "clientsecret",
            "xamzsignature",
        ]
        .contains(&key.as_str())
    }) {
        return Err(invalid(
            "Enter any access token in the separate sign-in field.",
        ));
    }
    Ok(url)
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Reading {
    pub period: NaiveDate,
    pub value: Option<f64>,
    pub published_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Preview {
    pub checked_rows: usize,
    pub selected_rows: usize,
    pub missing_values: usize,
    pub unreported_periods: Option<u64>,
    pub first_period: NaiveDate,
    pub latest_period: NaiveDate,
    pub received_at: DateTime<Utc>,
    pub response_sha256: String,
    pub sample: Vec<Reading>,
}

#[derive(Debug)]
pub struct Checked {
    pub source: Source,
    pub preview: Preview,
    started_at: DateTime<Utc>,
    rows: Vec<Reading>,
}

impl Checked {
    pub fn read(
        source: Source,
        body: &[u8],
        started_at: DateTime<Utc>,
        received_at: DateTime<Utc>,
    ) -> Result<Self> {
        source.endpoint()?;
        if started_at > received_at {
            return Err(invalid(
                "The check started after the response was received.",
            ));
        }
        if body.is_empty() || body.len() > MAX_BYTES {
            return Err(invalid("Use a response between 1 byte and 2 MiB."));
        }
        let mut selected = Collection::default();
        match source.format {
            Format::Csv => {
                let mut reader = csv::ReaderBuilder::new()
                    .trim(csv::Trim::All)
                    .from_reader(body);
                let headers = reader
                    .headers()
                    .map_err(|_| invalid("The CSV header could not be read."))?
                    .clone();
                let columns: BTreeMap<_, _> = headers
                    .iter()
                    .enumerate()
                    .map(|(i, name)| (name, i))
                    .collect();
                if columns.len() != headers.len() {
                    return Err(invalid("The CSV has duplicate column names."));
                }
                for record in reader.records() {
                    let record = record.map_err(|_| {
                        invalid("The CSV has an unreadable row or a different number of fields.")
                    })?;
                    selected.add(&source, received_at, |name| {
                        columns
                            .get(name)
                            .and_then(|&i| record.get(i))
                            .map(Cell::Text)
                    })?;
                }
            }
            Format::Json => {
                let doc: Value = serde_json::from_slice(body)
                    .map_err(|_| invalid("The response is not valid JSON."))?;
                let json_rows = doc
                    .pointer(&source.rows_path)
                    .and_then(Value::as_array)
                    .ok_or_else(|| invalid("The rows path does not point to a JSON list."))?;
                for row in json_rows {
                    let object = row.as_object().ok_or_else(|| {
                        invalid("Each selected JSON row must be an object with named fields.")
                    })?;
                    selected.add(&source, received_at, |name| {
                        object.get(name).map(Cell::Json)
                    })?;
                }
            }
        }
        let rows: Vec<_> = selected.rows.into_values().collect();
        let (Some(first), Some(last)) = (rows.first(), rows.last()) else {
            return Err(invalid(
                "The response contained no rows for the selected series.",
            ));
        };
        let preview = Preview {
            checked_rows: selected.checked_rows,
            selected_rows: rows.len(),
            missing_values: rows.iter().filter(|row| row.value.is_none()).count(),
            unreported_periods: gaps(source.cadence, first.period, last.period, rows.len()),
            first_period: first.period,
            latest_period: last.period,
            received_at,
            response_sha256: sha256(body),
            sample: rows.iter().rev().take(5).cloned().collect(),
        };
        Ok(Self {
            source,
            preview,
            started_at,
            rows,
        })
    }
}

#[derive(Default)]
struct Collection {
    rows: BTreeMap<NaiveDate, Reading>,
    checked_rows: usize,
}

impl Collection {
    fn add<'a>(
        &mut self,
        source: &Source,
        received_at: DateTime<Utc>,
        field: impl Fn(&str) -> Option<Cell<'a>>,
    ) -> Result<()> {
        self.checked_rows += 1;
        let line = self.checked_rows;
        if line > MAX_ROWS {
            return Err(invalid("Request at most 20,000 rows per response."));
        }
        let read = |name: &str| {
            field(name).ok_or_else(|| invalid(format!("Row {line} has no field named {name:?}.")))
        };
        if !source.select.field.is_empty()
            && read(&source.select.field)?.text() != Some(source.select.value.as_str())
        {
            return Ok(());
        }
        if !source.unit_check.field.is_empty()
            && read(&source.unit_check.field)?.text() != Some(source.unit_check.value.as_str())
        {
            return Err(invalid(format!("Row {line} uses an unexpected unit.")));
        }
        let period = read(&source.period_field)?
            .text()
            .and_then(|text| text.parse::<NaiveDate>().ok())
            .filter(|date| *date <= received_at.date_naive())
            .ok_or_else(|| {
                invalid(format!(
                    "Row {line} needs a date (YYYY-MM-DD) no later than the receipt date."
                ))
            })?;
        let value = read(&source.value_field)?.number().map_err(|()| {
            invalid(format!(
                "Row {line} needs a finite number or a blank value."
            ))
        })?;
        let published_at = if source.published_field.is_empty() {
            None
        } else {
            let cell = read(&source.published_field)?;
            if cell.empty() {
                None
            } else {
                Some(cell.text().and_then(|text| text.parse::<DateTime<Utc>>().ok())
                    .filter(|at| at.date_naive() >= period && *at <= received_at)
                    .ok_or_else(|| invalid(format!("Row {line} needs a publication time with a UTC offset between its date and the receipt.")))?)
            }
        };
        if !source.cadence.permits(period) {
            return Err(invalid(format!(
                "Row {line} has a date outside the selected frequency."
            )));
        }
        if self
            .rows
            .insert(
                period,
                Reading {
                    period,
                    value,
                    published_at,
                },
            )
            .is_some()
        {
            return Err(invalid(format!(
                "More than one selected row for {period}. Add an exact match or narrow the response."
            )));
        }
        Ok(())
    }
}

enum Cell<'a> {
    Text(&'a str),
    Json(&'a Value),
}

impl Cell<'_> {
    fn text(&self) -> Option<&str> {
        match self {
            Self::Text(text) => Some(text),
            Self::Json(value) => value.as_str(),
        }
    }

    fn empty(&self) -> bool {
        matches!(self, Self::Json(Value::Null))
            || self
                .text()
                .is_some_and(|value| matches!(value.trim(), "" | "null"))
    }

    fn number(&self) -> std::result::Result<Option<f64>, ()> {
        if self.empty() {
            return Ok(None);
        }
        let value = match self {
            Self::Json(Value::Number(number)) => number.as_f64(),
            _ => self.text().and_then(|text| text.trim().parse().ok()),
        };
        value
            .filter(|value| value.is_finite())
            .map(normalized_float)
            .map(Some)
            .ok_or(())
    }
}

fn gaps(cadence: Cadence, first: NaiveDate, last: NaiveDate, rows: usize) -> Option<u64> {
    let months = i64::from(last.year() - first.year()) * 12 + i64::from(last.month())
        - i64::from(first.month());
    let step = match cadence {
        Cadence::Monthly => 1,
        Cadence::Quarterly => 3,
        Cadence::Annual => 12,
        Cadence::Daily | Cadence::Irregular => return None,
    };
    let periods = (months / step + 1).max(0) as u64;
    Some(periods.saturating_sub(rows as u64))
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Record {
    pub observation: Observation,
    pub first_seen_at: DateTime<Utc>,
    pub certified_at: DateTime<Utc>,
    pub response_sha256: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Check {
    pub started_at: DateTime<Utc>,
    pub at: DateTime<Utc>,
    pub health: Health,
    pub detail: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct History {
    source: Source,
    records: Vec<Record>,
    last_check: Check,
    latest_receipt: DateTime<Utc>,
}

#[derive(Debug, Serialize)]
pub struct View {
    pub source: Source,
    pub cutoff: DateTime<Utc>,
    pub observations: Vec<Record>,
    pub missing_values: usize,
    pub unreported_periods: Option<u64>,
    pub freshness: Freshness,
    pub last_check: Option<Check>,
    pub policy: &'static str,
    pub input_digest: String,
}

impl History {
    pub fn source(&self) -> &Source {
        &self.source
    }

    pub(crate) fn records(&self) -> &[Record] {
        &self.records
    }

    pub fn accept(
        previous: Option<Self>,
        checked: Checked,
        certified_at: DateTime<Utc>,
    ) -> Result<(Self, usize)> {
        let received_at = checked.preview.received_at;
        if certified_at < received_at {
            return Err(invalid("The source certification time precedes receipt."));
        }
        let mut history = previous.unwrap_or_else(|| Self {
            source: checked.source.clone(),
            records: Vec::new(),
            last_check: Check {
                started_at: checked.started_at,
                at: certified_at,
                health: Health::Available,
                detail: String::new(),
            },
            latest_receipt: received_at,
        });
        if history.source != checked.source {
            return Err(invalid(
                "These settings differ from the saved series. Give the new series its own source ID.",
            ));
        }
        if checked.started_at < history.last_check.started_at
            || received_at < history.latest_receipt
            || certified_at < history.last_check.at
        {
            return Err(invalid(
                "A newer check has already been saved. Preview the source again.",
            ));
        }
        let latest = history.latest(None);
        let mut incoming = Vec::new();
        for reading in checked.rows {
            let before = latest.get(&reading.period).map(|row| &row.observation);
            if before.is_some_and(|row| {
                row.value == reading.value && row.published_at == reading.published_at
            }) {
                continue;
            }
            let revision = before
                .map_or(0, |row| row.revision)
                .checked_add(1)
                .ok_or_else(|| invalid("Observation revision limit reached."))?;
            incoming.push(Record {
                observation: Observation {
                    provider: history.source.provider.clone(),
                    series_key: history.source.series_key.clone(),
                    period: reading.period,
                    revision,
                    published_at: reading.published_at,
                    unit: history.source.unit,
                    value: reading.value,
                },
                first_seen_at: received_at,
                certified_at,
                response_sha256: checked.preview.response_sha256.clone(),
            });
        }
        let inserted = incoming.len();
        if history.records.len() + inserted > MAX_VINTAGES {
            return Err(invalid(
                "This series reached 50,000 saved revisions. Export it before starting a new collection.",
            ));
        }
        history.records.extend(incoming);
        history.latest_receipt = received_at;
        history.last_check = Check {
            started_at: checked.started_at,
            at: certified_at,
            health: Health::Available,
            detail: format!("{inserted} new or revised observations."),
        };
        Ok((history, inserted))
    }

    pub fn record_failure(&mut self, started: DateTime<Utc>, at: DateTime<Utc>, health: Health) {
        if started < self.last_check.started_at
            || at < self.last_check.at
            || at < started
            || health == Health::Available
        {
            return;
        }
        let detail = match health {
            Health::CredentialsRequired => "The source requested sign-in.",
            Health::Rejected => "The response did not pass the source checks.",
            _ => "The source could not be reached.",
        };
        self.last_check = Check {
            started_at: started,
            at,
            health,
            detail: detail.into(),
        };
    }

    fn latest(&self, cutoff: Option<DateTime<Utc>>) -> BTreeMap<NaiveDate, &Record> {
        let mut latest: BTreeMap<_, &Record> = BTreeMap::new();
        for row in &self.records {
            let data = &row.observation;
            if cutoff
                .is_none_or(|at| row.certified_at <= at && data.known_at(row.first_seen_at, at))
            {
                latest
                    .entry(data.period)
                    .and_modify(|old| {
                        if old.observation.revision < data.revision {
                            *old = row;
                        }
                    })
                    .or_insert(row);
            }
        }
        latest
    }

    pub fn as_of(&self, cutoff: DateTime<Utc>) -> Result<View> {
        let observations: Vec<_> = self.latest(Some(cutoff)).into_values().cloned().collect();
        let newest = observations
            .iter()
            .rfind(|row| row.observation.value.is_some());
        let freshness = newest.map_or(Freshness::Unavailable, |row| {
            if (cutoff.date_naive() - row.observation.period).num_days()
                <= i64::from(self.source.fresh_days)
            {
                Freshness::Fresh
            } else {
                Freshness::Stale
            }
        });
        let unreported_periods =
            observations
                .first()
                .zip(observations.last())
                .and_then(|(first, last)| {
                    gaps(
                        self.source.cadence,
                        first.observation.period,
                        last.observation.period,
                        observations.len(),
                    )
                });
        Ok(View {
            source: self.source.clone(),
            cutoff,
            missing_values: observations
                .iter()
                .filter(|row| row.observation.value.is_none())
                .count(),
            unreported_periods,
            freshness,
            last_check: (self.last_check.at <= cutoff).then(|| self.last_check.clone()),
            input_digest: digest(&(POLICY, &self.source, cutoff, &observations))?,
            policy: POLICY,
            observations,
        })
    }

    pub(crate) fn validate_stored(&self) -> Result<()> {
        self.source.endpoint()?;
        if self.records.is_empty()
            || self.records.len() > MAX_VINTAGES
            || self.latest_receipt > self.last_check.at
            || self.last_check.started_at > self.last_check.at
        {
            return Err(invalid("Invalid saved source history."));
        }
        let series = self.source.series();
        let mut seen = BTreeSet::new();
        for row in &self.records {
            let data = &row.observation;
            data.validate_series(&series)?;
            if !seen.insert((data.period, data.revision))
                || row.first_seen_at > self.latest_receipt
                || row.certified_at < row.first_seen_at
                || row.certified_at > self.last_check.at
                || data.period > row.first_seen_at.date_naive()
                || data.published_at.is_some_and(|at| at > row.first_seen_at)
                || !valid_sha256(&row.response_sha256)
            {
                return Err(invalid("Invalid saved source revision or receipt."));
            }
        }
        Ok(())
    }
}

impl View {
    pub fn csv(&self) -> Result<String> {
        let mut csv = csv::Writer::from_writer(Vec::new());
        let error = |_| invalid("Could not write the source observations as CSV.");
        csv.write_record([
            "provider",
            "series_key",
            "period",
            "revision",
            "unit",
            "value",
            "published_at",
            "first_seen_at",
            "certified_at",
            "response_sha256",
            "known_by",
            "input_digest",
        ])
        .map_err(error)?;
        for row in &self.observations {
            let data = &row.observation;
            csv.write_record([
                data.provider.clone(),
                data.series_key.clone(),
                data.period.to_string(),
                data.revision.to_string(),
                data.unit.to_string(),
                data.value
                    .map_or_else(String::new, |value| value.to_string()),
                data.published_at
                    .map_or_else(String::new, |at| at.to_rfc3339()),
                row.first_seen_at.to_rfc3339(),
                row.certified_at.to_rfc3339(),
                row.response_sha256.clone(),
                self.cutoff.to_rfc3339(),
                self.input_digest.clone(),
            ])
            .map_err(error)?;
        }
        let bytes = csv
            .into_inner()
            .map_err(|_| invalid("Could not finish the CSV."))?;
        String::from_utf8(bytes).map_err(|_| invalid("The CSV could not be encoded as UTF-8."))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIRST: &str = "2026-11-02T11:00:00Z";
    const LATER: &str = "2026-11-04T11:00:00Z";
    const CSV: &[u8] = b"period,rate,release,market,unit\n2026-08-31,0,2026-09-02T10:00:00-04:00,bills,pct\n2026-10-31,,2026-11-01T15:00:00Z,bills,pct\n2026-10-31,5,,notes,pct\n";

    fn csv_source() -> Source {
        Source {
            format: Format::Csv,
            rows_path: String::new(),
            period_field: "period".into(),
            value_field: "rate".into(),
            published_field: "release".into(),
            select: FieldMatch {
                field: "market".into(),
                value: "bills".into(),
            },
            unit_check: FieldMatch {
                field: "unit".into(),
                value: "pct".into(),
            },
            ..Source::treasury()
        }
    }

    #[test]
    fn retains_zero_blanks_and_revisions_with_separate_clocks() {
        let first: DateTime<Utc> = FIRST.parse().unwrap();
        let later: DateTime<Utc> = LATER.parse().unwrap();
        let source = csv_source();
        let checked = Checked::read(source.clone(), CSV, first, first).unwrap();
        assert_eq!(
            (checked.preview.checked_rows, checked.preview.selected_rows),
            (3, 2)
        );
        assert_eq!(
            (
                checked.preview.missing_values,
                checked.preview.unreported_periods
            ),
            (1, Some(1))
        );
        let (history, count) = History::accept(None, checked, first).unwrap();
        assert_eq!(count, 2);
        let old = history.as_of(first).unwrap();
        assert_eq!(old.observations[0].observation.value, Some(0.0));
        assert_eq!(old.observations[1].observation.value, None);
        assert_eq!(
            old.observations[0]
                .observation
                .published_at
                .unwrap()
                .to_rfc3339(),
            "2026-09-02T14:00:00+00:00"
        );
        let repeat = Checked::read(
            source.clone(),
            CSV,
            first + chrono::TimeDelta::seconds(1),
            first + chrono::TimeDelta::seconds(1),
        )
        .unwrap();
        let (history, count) =
            History::accept(Some(history), repeat, first + chrono::TimeDelta::seconds(1)).unwrap();
        assert_eq!(count, 0);
        let revision = String::from_utf8(CSV.to_vec())
            .unwrap()
            .replace("2026-10-31,,", "2026-10-31,4.014,");
        let changed = Checked::read(source.clone(), revision.as_bytes(), later, later).unwrap();
        let (mut history, count) = History::accept(Some(history), changed, later).unwrap();
        assert_eq!(count, 1);
        assert!(
            history
                .as_of(first - chrono::TimeDelta::nanoseconds(1))
                .unwrap()
                .observations
                .is_empty()
        );
        assert_eq!(history.as_of(first).unwrap().input_digest, old.input_digest);
        let now = history.as_of(later).unwrap();
        assert_eq!(now.observations[1].observation.revision, 2);
        assert_eq!(now.observations[1].first_seen_at, later);
        history.record_failure(first, later, Health::Rejected);
        assert_eq!(
            history.as_of(later).unwrap().last_check.unwrap().health,
            Health::Available
        );
        history.validate_stored().unwrap();
        let stale = Checked::read(source, CSV, first, later).unwrap();
        assert!(History::accept(Some(history), stale, later).is_err());
    }

    #[test]
    fn refuses_ambiguous_series_unknown_fields_unexpected_units_and_secret_urls() {
        let at = FIRST.parse().unwrap();
        let source = csv_source();
        let text = String::from_utf8(CSV.to_vec()).unwrap();
        for (from, to) in [
            ("notes,pct", "bills,pct"),
            ("bills,pct", "bills,basis_points"),
            ("period,rate", "period,other"),
            ("period,rate", "period,period"),
            ("2026-08-31,0", "2026-08-30,0"),
            ("2026-08-31,0", "2026-08-31,NaN"),
            ("2026-08-31,0", "2027-08-31,0"),
        ] {
            let invalid = text.replace(from, to);
            assert!(
                Checked::read(source.clone(), invalid.as_bytes(), at, at).is_err(),
                "{to}"
            );
        }
        for endpoint in [
            "http://metrics.example.org",
            "https://charts.internal/data",
            "https://127.0.0.1/data",
            "https://charts.example.org/?api%5Fkey=sample",
            "https://operator@charts.example.org/data",
            "https://charts.example.org/data#fragment",
        ] {
            let altered = Source {
                endpoint: endpoint.into(),
                ..source.clone()
            };
            assert!(altered.endpoint().is_err(), "{endpoint}");
        }
    }
}
