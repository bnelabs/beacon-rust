//! Independently recorded U.S. bank failures and the editions BEACON has received.

use std::collections::{BTreeMap, BTreeSet};

use chrono::{DateTime, NaiveDate, Utc};
use serde::{Deserialize, Serialize};

use crate::{Result, digest, invalid, sha256, valid_sha256};

pub const CLOSURES_URL: &str = "https://www.fdic.gov/bank-failures/download-data.csv";
pub const SOURCE_URL: &str = "https://www.fdic.gov/bank-failures/failed-bank-list";
pub const BANKFIND_URL: &str = "https://banks.data.fdic.gov/bankfind-suite/failures/help";
pub const TERMS_URL: &str = "https://www.fdic.gov/about/website-policies";
pub const BANKFIND_FIELDS: &str =
    "NAME,CERT,FIN,CITYST,FAILDATE,RESTYPE,QBFDEP,QBFASSET,COST,RESTYPE1";
pub const BANKFIND_REQUEST: &str = "https://api.fdic.gov/banks/failures?filters=RESTYPE%3AFAILURE&fields=NAME%2CCERT%2CFIN%2CCITYST%2CFAILDATE%2CRESTYPE%2CQBFDEP%2CQBFASSET%2CCOST%2CRESTYPE1&sort_by=FAILDATE&sort_order=ASC&limit=10000&offset=0";
pub const MAX_CLOSURES_BYTES: usize = 512 * 1024;
pub const MAX_BANKFIND_BYTES: usize = 2 * 1024 * 1024;
const MAX_EVENTS: usize = 10_000;
const FIRST_DATE: NaiveDate = NaiveDate::from_ymd_opt(1934, 1, 1).unwrap();
const LIST_START: NaiveDate = NaiveDate::from_ymd_opt(2000, 10, 1).unwrap();

/// Approximate state positions for the headquarters view. County and branch locations are out of scope.
pub const STATE_TILES: &[[&str; 12]] = &[
    ["", "", "", "", "", "", "", "", "", "", "", "ME"],
    ["", "", "", "", "", "", "", "", "", "VT", "NH", ""],
    [
        "WA", "ID", "MT", "ND", "MN", "WI", "MI", "", "NY", "MA", "", "",
    ],
    [
        "OR", "NV", "WY", "SD", "IA", "IL", "IN", "OH", "PA", "NJ", "CT", "RI",
    ],
    [
        "CA", "UT", "CO", "NE", "MO", "KY", "WV", "VA", "MD", "DE", "", "",
    ],
    [
        "", "AZ", "NM", "KS", "AR", "TN", "NC", "SC", "DC", "", "", "",
    ],
    ["", "", "", "OK", "LA", "MS", "AL", "GA", "", "", "", ""],
    ["AK", "HI", "", "TX", "", "", "", "FL", "", "PR", "VI", ""],
];

#[derive(Clone, Copy, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Identity {
    Historical { bankfind_id: u32 },
    Closure { certificate: u32, fund: u32 },
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Failure {
    pub identity: Identity,
    pub name: String,
    pub city: String,
    pub state: String,
    pub closed_on: NaiveDate,
    pub certificate: Option<u32>,
    pub fund: Option<u32>,
    pub acquiring_institution: Option<String>,
    pub bankfind: Option<BankFind>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct BankFind {
    pub id: u32,
    pub resolution_code: String,
    pub last_assets_usd: Option<u64>,
    pub last_deposits_usd: Option<u64>,
    pub estimated_loss_usd: Option<i64>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Receipt {
    pub received_at: DateTime<Utc>,
    pub bankfind_index_created_at: DateTime<Utc>,
    pub closure_list_sha256: String,
    pub bankfind_response_sha256: String,
    pub content_sha256: String,
    pub events: usize,
    pub closure_list_events: usize,
    pub matched_events: usize,
    pub last_closed_on: NaiveDate,
}

pub struct Collection {
    receipt: Receipt,
    events: BTreeMap<Identity, Failure>,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct History {
    editions: Vec<Edition>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Edition {
    receipt: Receipt,
    changed: Vec<Failure>,
    removed: Vec<Identity>,
}

#[derive(Clone, Debug, Serialize)]
pub struct View {
    pub known_by: DateTime<Utc>,
    pub closure_list_url: &'static str,
    pub bankfind_url: &'static str,
    pub receipt: Option<Receipt>,
    pub events: Vec<Failure>,
}

impl View {
    pub fn select(
        &mut self,
        state: Option<&str>,
        from: Option<NaiveDate>,
        through: Option<NaiveDate>,
    ) -> Result<()> {
        if state.is_some_and(|code| !valid_state(code))
            || from.zip(through).is_some_and(|(start, end)| start > end)
        {
            return Err(invalid(
                "Choose a two-letter U.S. state or territory code and dates in order.",
            ));
        }
        self.events.retain(|event| {
            state.is_none_or(|code| event.state == code)
                && from.is_none_or(|date| event.closed_on >= date)
                && through.is_none_or(|date| event.closed_on <= date)
        });
        Ok(())
    }

    pub fn csv(&self) -> Result<Vec<u8>> {
        let mut output = Vec::new();
        let mut writer = csv::Writer::from_writer(&mut output);
        writer
            .write_record([
                "closed_on",
                "institution",
                "city",
                "state",
                "fdic_certificate",
                "resolution_fund",
                "acquiring_institution",
                "bankfind_id",
                "last_assets_usd",
                "last_deposits_usd",
                "estimated_loss_usd",
                "received_at",
                "edition_sha256",
            ])
            .map_err(csv_error)?;
        if let Some(receipt) = &self.receipt {
            for event in &self.events {
                let bankfind = event.bankfind.as_ref();
                writer
                    .serialize((
                        event.closed_on,
                        spreadsheet_text(&event.name),
                        spreadsheet_text(&event.city),
                        &event.state,
                        event.certificate,
                        event.fund,
                        event.acquiring_institution.as_deref().map(spreadsheet_text),
                        bankfind.map(|item| item.id),
                        bankfind.and_then(|item| item.last_assets_usd),
                        bankfind.and_then(|item| item.last_deposits_usd),
                        bankfind.and_then(|item| item.estimated_loss_usd),
                        receipt.received_at,
                        &receipt.content_sha256,
                    ))
                    .map_err(csv_error)?;
            }
        }
        writer.flush().map_err(|error| {
            invalid(format!("Could not finish the bank failure CSV ({error})."))
        })?;
        drop(writer);
        Ok(output)
    }
}

fn spreadsheet_text(value: &str) -> std::borrow::Cow<'_, str> {
    if value.starts_with(['=', '+', '-', '@']) {
        format!("'{value}").into()
    } else {
        value.into()
    }
}

impl Collection {
    pub fn parse(closure_list: &[u8], bankfind: &[u8], received_at: DateTime<Utc>) -> Result<Self> {
        let mut events = read_closures(closure_list)?;
        let closure_list_events = events.len();
        let response = read_bankfind(bankfind)?;
        let mut matched_events = 0;
        let mut ids = BTreeSet::new();
        for item in response.data {
            let older_event = item.data.into_failure()?;
            let source_id = older_event.bankfind.as_ref().expect("BankFind parsed").id;
            if !ids.insert(source_id) {
                return Err(invalid(
                    "The FDIC BankFind response repeats a source record.",
                ));
            }
            match older_event.identity {
                Identity::Historical { .. } => {
                    events.insert(older_event.identity, older_event);
                }
                Identity::Closure { certificate, fund } => {
                    let current = events.get_mut(&older_event.identity).ok_or_else(|| {
                        invalid(format!("The FDIC closure list is missing bank {certificate}, fund {fund}, shown in BankFind."))
                    })?;
                    if current.closed_on != older_event.closed_on
                        || current.state != older_event.state
                        || current.bankfind.is_some()
                    {
                        return Err(invalid(format!(
                            "The FDIC sources disagree on bank {certificate}, fund {fund}."
                        )));
                    }
                    current.bankfind = older_event.bankfind;
                    matched_events += 1;
                }
            }
        }
        let receipt = Receipt {
            received_at,
            bankfind_index_created_at: response.meta.index.create_timestamp,
            closure_list_sha256: sha256(closure_list),
            bankfind_response_sha256: sha256(bankfind),
            content_sha256: digest(&events.values().collect::<Vec<_>>())?,
            events: events.len(),
            closure_list_events,
            matched_events,
            last_closed_on: events
                .values()
                .map(|event| event.closed_on)
                .max()
                .ok_or_else(|| invalid("The FDIC response has no closures."))?,
        };
        verify_records(events.values(), &receipt)?;
        Ok(Self { receipt, events })
    }
}

impl History {
    pub fn is_empty(&self) -> bool {
        self.editions.is_empty()
    }

    pub fn accept(&mut self, collection: Collection) -> Result<bool> {
        let Collection { receipt, events } = collection;
        if let Some(last) = self.editions.last() {
            if receipt.content_sha256 == last.receipt.content_sha256 {
                return Ok(false);
            }
            if receipt.received_at <= last.receipt.received_at
                || receipt.bankfind_index_created_at < last.receipt.bankfind_index_created_at
                || receipt.last_closed_on < last.receipt.last_closed_on
            {
                return Err(invalid(
                    "The FDIC edition is older than the one already saved.",
                ));
            }
        }
        let previous = self.records_at(receipt.received_at).0;
        let removed = previous
            .keys()
            .filter(|id| !events.contains_key(id))
            .copied()
            .collect();
        let changed = events
            .into_values()
            .filter(|event| {
                previous
                    .get(&event.identity)
                    .is_none_or(|old| *old != event)
            })
            .collect();
        self.editions.push(Edition {
            receipt,
            changed,
            removed,
        });
        Ok(true)
    }

    pub fn as_of(&self, known_by: DateTime<Utc>) -> View {
        let (records, receipt) = self.records_at(known_by);
        let mut events: Vec<_> = records.into_values().cloned().collect();
        events.sort_unstable_by_key(|event| (std::cmp::Reverse(event.closed_on), event.identity));
        View {
            known_by,
            closure_list_url: SOURCE_URL,
            bankfind_url: BANKFIND_URL,
            receipt: receipt.cloned(),
            events,
        }
    }

    pub fn verify(&self) -> Result<()> {
        let mut records = BTreeMap::new();
        let mut previous: Option<&Receipt> = None;
        for edition in &self.editions {
            let receipt = &edition.receipt;
            if previous.is_some_and(|last| {
                receipt.received_at <= last.received_at
                    || receipt.bankfind_index_created_at < last.bankfind_index_created_at
                    || receipt.last_closed_on < last.last_closed_on
                    || receipt.content_sha256 == last.content_sha256
            }) || !edition.removed.windows(2).all(|pair| pair[0] < pair[1])
                || !edition
                    .changed
                    .windows(2)
                    .all(|pair| pair[0].identity < pair[1].identity)
            {
                return Err(invalid(
                    "The saved FDIC editions are out of order or repeat a record.",
                ));
            }
            for key in &edition.removed {
                if records.remove(key).is_none()
                    || edition
                        .changed
                        .binary_search_by_key(key, |event| event.identity)
                        .is_ok()
                {
                    return Err(invalid("A saved FDIC edition has an inconsistent removal."));
                }
            }
            for event in &edition.changed {
                records.insert(event.identity, event);
            }
            verify_records(records.values().copied(), receipt)?;
            previous = Some(receipt);
        }
        Ok(())
    }

    fn records_at(
        &self,
        known_by: DateTime<Utc>,
    ) -> (BTreeMap<Identity, &Failure>, Option<&Receipt>) {
        let mut records = BTreeMap::new();
        let mut receipt = None;
        for edition in self
            .editions
            .iter()
            .take_while(|edition| edition.receipt.received_at <= known_by)
        {
            for key in &edition.removed {
                records.remove(key);
            }
            for event in &edition.changed {
                records.insert(event.identity, event);
            }
            receipt = Some(&edition.receipt);
        }
        (records, receipt)
    }
}

fn verify_records<'a>(records: impl Iterator<Item = &'a Failure>, receipt: &Receipt) -> Result<()> {
    let records: Vec<_> = records.collect();
    let mut modern = 0;
    let mut matched = 0;
    let mut historical = 0;
    let mut bankfind_ids = BTreeSet::new();
    for event in &records {
        let fields_agree = match event.identity {
            Identity::Closure { certificate, fund } => {
                modern += 1;
                matched += usize::from(event.bankfind.is_some());
                certificate != 0
                    && fund != 0
                    && event.certificate == Some(certificate)
                    && event.fund == Some(fund)
                    && event.closed_on >= LIST_START
            }
            Identity::Historical { bankfind_id } => {
                historical += 1;
                event
                    .bankfind
                    .as_ref()
                    .is_some_and(|item| item.id == bankfind_id)
                    && event.closed_on < LIST_START
                    && event.acquiring_institution.is_none()
            }
        };
        if !fields_agree
            || !(FIRST_DATE..=receipt.received_at.date_naive()).contains(&event.closed_on)
            || !valid_state(&event.state)
            || !valid_text(&event.name)
            || !valid_text(&event.city)
            || event.certificate == Some(0)
            || event.fund == Some(0)
            || !event
                .acquiring_institution
                .as_deref()
                .is_none_or(valid_text)
            || event.bankfind.as_ref().is_some_and(|item| {
                item.id == 0 || !bankfind_ids.insert(item.id) || !valid_text(&item.resolution_code)
            })
        {
            return Err(invalid(
                "A saved FDIC record has inconsistent identity, dates or location.",
            ));
        }
    }
    if modern == 0
        || matched == 0
        || historical == 0
        || records.len() > MAX_EVENTS
        || receipt.events != records.len()
        || receipt.closure_list_events != modern
        || receipt.matched_events != matched
        || receipt.bankfind_index_created_at > receipt.received_at
        || Some(receipt.last_closed_on) != records.iter().map(|event| event.closed_on).max()
        || !valid_sha256(&receipt.closure_list_sha256)
        || !valid_sha256(&receipt.bankfind_response_sha256)
        || receipt.content_sha256 != digest(&records)?
    {
        return Err(invalid(
            "The FDIC archive coverage, dates or checksum do not match.",
        ));
    }
    Ok(())
}

fn valid_text(text: &str) -> bool {
    !text.is_empty()
        && text.len() <= 300
        && text.trim() == text
        && !text.chars().any(char::is_control)
}

pub fn valid_state(state: &str) -> bool {
    "AK AL AR AS AZ CA CO CT DC DE FL FM GA GU HI IA ID IL IN KS KY LA MA MD ME MH MI MN MO MP MS MT NC ND NE NH NJ NM NV NY OH OK OR PA PR PW RI SC SD TN TX UT VA VI VT WA WI WV WY"
        .split_ascii_whitespace().any(|code| code == state)
}

fn read_closures(bytes: &[u8]) -> Result<BTreeMap<Identity, Failure>> {
    if bytes.len() > MAX_CLOSURES_BYTES {
        return Err(invalid("The FDIC closure list exceeds 512 KiB."));
    }
    let text = decode_csv(bytes);
    let mut reader = csv::ReaderBuilder::new()
        .trim(csv::Trim::All)
        .from_reader(text.as_bytes());
    let expected = [
        "Bank Name",
        "City",
        "State",
        "Cert",
        "Acquiring Institution",
        "Closing Date",
        "Fund",
    ];
    if !reader
        .headers()
        .map_err(csv_error)?
        .iter()
        .map(str::trim)
        .eq(expected)
    {
        return Err(invalid("The FDIC closure list has unexpected columns."));
    }
    let mut events = BTreeMap::new();
    for row in reader.records() {
        let row = row.map_err(csv_error)?;
        let certificate = parse_number(&row[3])?;
        let fund = parse_number(&row[6])?;
        let key = Identity::Closure { certificate, fund };
        let acquirer = row[4].trim();
        let event = Failure {
            identity: key,
            name: row[0].trim().to_owned(),
            city: row[1].trim().to_owned(),
            state: row[2].trim().to_uppercase(),
            closed_on: NaiveDate::parse_from_str(&row[5], "%d-%b-%y")
                .map_err(|_| invalid("The FDIC closure list has an unreadable closing date."))?,
            certificate: Some(certificate),
            fund: Some(fund),
            acquiring_institution: (!acquirer.is_empty()
                && !acquirer.eq_ignore_ascii_case("no acquirer"))
            .then(|| acquirer.to_owned()),
            bankfind: None,
        };
        if events.insert(key, event).is_some() || events.len() > MAX_EVENTS {
            return Err(invalid(
                "The FDIC closure list repeats a record or exceeds the event limit.",
            ));
        }
    }
    Ok(events)
}

fn csv_error(error: csv::Error) -> crate::Error {
    invalid(format!(
        "The FDIC closure list could not be read ({error})."
    ))
}

fn decode_csv(bytes: &[u8]) -> String {
    if let Ok(text) = std::str::from_utf8(bytes) {
        return text.trim_start_matches('\u{feff}').to_owned();
    }
    // The FDIC file has also shipped Windows-1252 nonbreaking spaces and dashes.
    const WINDOWS_PUNCTUATION: [char; 32] = [
        '€', '\u{81}', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', '\u{8d}', 'Ž',
        '\u{8f}', '\u{90}', '‘', '’', '“', '”', '•', '–', '—', '˜', '™', 'š', '›', 'œ', '\u{9d}',
        'ž', 'Ÿ',
    ];
    bytes
        .iter()
        .map(|&byte| match byte {
            0x80..=0x9f => WINDOWS_PUNCTUATION[(byte - 0x80) as usize],
            _ => char::from(byte),
        })
        .collect()
}

#[derive(Deserialize)]
struct Response {
    meta: Metadata,
    data: Vec<Data>,
}

#[derive(Deserialize)]
struct Metadata {
    total: usize,
    parameters: Parameters,
    index: Index,
}

#[derive(Deserialize)]
struct Parameters {
    filters: String,
    fields: String,
    limit: String,
    offset: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Index {
    create_timestamp: DateTime<Utc>,
}

#[derive(Deserialize)]
struct Data {
    data: RawBankFind,
}

#[derive(Deserialize)]
#[serde(rename_all = "UPPERCASE")]
struct RawBankFind {
    id: String,
    name: String,
    cert: Option<u32>,
    fin: String,
    cityst: String,
    faildate: String,
    restype: String,
    restype1: String,
    qbfdep: Option<f64>,
    qbfasset: Option<f64>,
    cost: Option<f64>,
}

fn read_bankfind(bytes: &[u8]) -> Result<Response> {
    if bytes.len() > MAX_BANKFIND_BYTES {
        return Err(invalid("The FDIC BankFind response exceeds 2 MiB."));
    }
    let response: Response = serde_json::from_slice(bytes)?;
    let metadata = &response.meta;
    if metadata.total != response.data.len()
        || !(1..=MAX_EVENTS).contains(&metadata.total)
        || metadata.parameters.filters != "RESTYPE:FAILURE"
        || metadata.parameters.fields != BANKFIND_FIELDS
        || metadata.parameters.offset != "0"
        || metadata.parameters.limit != "10000"
    {
        return Err(invalid(
            "Choose the full FDIC BankFind response for failures, with all specified fields.",
        ));
    }
    Ok(response)
}

impl RawBankFind {
    fn into_failure(self) -> Result<Failure> {
        if self.restype != "FAILURE" {
            return Err(invalid(
                "The FDIC BankFind response includes an assistance transaction.",
            ));
        }
        let (city, state) = self
            .cityst
            .rsplit_once(',')
            .ok_or_else(|| invalid("A BankFind failure has no headquarters state."))?;
        let id = parse_number(&self.id)?;
        let fund = if self.fin == "0" {
            None
        } else {
            Some(parse_number(&self.fin)?)
        };
        let closed_on = NaiveDate::parse_from_str(&self.faildate, "%m/%d/%Y")
            .map_err(|_| invalid("A BankFind failure has an unreadable effective date."))?;
        let identity = if closed_on < LIST_START {
            Identity::Historical { bankfind_id: id }
        } else {
            Identity::Closure {
                certificate: self
                    .cert
                    .ok_or_else(|| invalid("A BankFind closure has no FDIC certificate."))?,
                fund: fund.ok_or_else(|| invalid("A BankFind closure has no resolution fund."))?,
            }
        };
        Ok(Failure {
            identity,
            name: self.name.trim().to_owned(),
            city: city.trim().to_owned(),
            state: state.trim().to_owned(),
            closed_on,
            certificate: self.cert,
            fund,
            acquiring_institution: None,
            bankfind: Some(BankFind {
                id,
                resolution_code: self.restype1,
                last_assets_usd: dollars(self.qbfasset)?,
                last_deposits_usd: dollars(self.qbfdep)?,
                estimated_loss_usd: self.cost.map(usd_amount).transpose()?,
            }),
        })
    }
}

fn parse_number(value: &str) -> Result<u32> {
    value
        .parse::<u32>()
        .ok()
        .filter(|&number| number != 0)
        .ok_or_else(|| invalid("An FDIC record has an invalid number for its identity."))
}

fn dollars(thousands: Option<f64>) -> Result<Option<u64>> {
    thousands
        .map(|number| {
            if number < 0.0 {
                return Err(invalid("A BankFind asset or deposit balance is negative."));
            }
            Ok(usd_amount(number)? as u64)
        })
        .transpose()
}

fn usd_amount(thousands: f64) -> Result<i64> {
    if thousands.abs() <= 9_000_000_000_000.0 {
        Ok((thousands * 1_000.0).round() as i64)
    } else {
        Err(invalid("A BankFind amount in thousands of USD is invalid."))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const CLOSURES: &str = "Bank Name\u{a0},City,State,Cert,Acquiring Institution,Closing Date,Fund\nSilicon Valley Bank,Santa Clara,CA,24735,Bridge Bank,10-Mar-23,10539\n";
    const NEW_CLOSURE: &str = "A new closure,Chicago,IL,825,No Acquirer,01-Nov-24,12000\n";

    fn bankfind() -> Vec<u8> {
        serde_json::to_vec(&json!({
            "meta": {"total": 2, "parameters": {"filters": "RESTYPE:FAILURE", "fields": BANKFIND_FIELDS,
                "limit": "10000", "offset": "0"}, "index": {"createTimestamp": "2024-10-31T15:16:13Z"}},
            "data": [
                {"data": {"NAME": "HISTORICAL BANK", "CERT": null, "FIN": "0", "CITYST": "PITTSBURGH, PA",
                    "FAILDATE": "4/19/1934", "RESTYPE": "FAILURE", "QBFDEP": 1064, "QBFASSET": null, "COST": -432.7098,
                    "RESTYPE1": "PO", "ID": "2"}},
                {"data": {"NAME": "SILICON VALLEY BANK", "CERT": 24735, "FIN": "10539", "CITYST": "SANTA CLARA, CA",
                    "FAILDATE": "3/10/2023", "RESTYPE": "FAILURE", "QBFDEP": 175378000, "QBFASSET": 209026000,
                    "COST": 18744254.463, "RESTYPE1": "PA", "ID": "4105"}}
            ]
        })).unwrap()
    }

    #[test]
    fn retains_local_editions_and_keeps_missing_money_null() {
        let earlier = "2024-11-01T12:00:00Z".parse().unwrap();
        let later = "2024-11-02T12:00:00Z".parse().unwrap();
        let first = Collection::parse(CLOSURES.as_bytes(), &bankfind(), earlier).unwrap();
        let second_csv = format!("{CLOSURES}{NEW_CLOSURE}");
        let second = Collection::parse(second_csv.as_bytes(), &bankfind(), later).unwrap();
        let mut history = History::default();
        assert!(history.accept(first).unwrap());
        assert!(history.accept(second).unwrap());
        assert!(
            history
                .as_of(earlier - chrono::TimeDelta::seconds(1))
                .events
                .is_empty()
        );
        let before = history.as_of(earlier);
        assert_eq!(before.events.len(), 2);
        assert_eq!(
            before.events[0]
                .bankfind
                .as_ref()
                .unwrap()
                .estimated_loss_usd,
            Some(18_744_254_463)
        );
        assert!(before.events[1].certificate.is_none());
        let historical = before.events[1].bankfind.as_ref().unwrap();
        assert_eq!(historical.last_assets_usd, None);
        assert_eq!(historical.estimated_loss_usd, Some(-432_710));
        let after = history.as_of(later);
        assert_eq!(after.events.len(), 3);
        assert!(after.events[0].bankfind.is_none());
        assert!(after.events[0].acquiring_institution.is_none());
        let unchanged = Collection::parse(second_csv.as_bytes(), &bankfind(), later).unwrap();
        assert!(!history.accept(unchanged).unwrap());
        let stale = Collection::parse(
            CLOSURES.as_bytes(),
            &bankfind(),
            later + chrono::TimeDelta::days(1),
        )
        .unwrap();
        assert!(history.accept(stale).is_err());
        assert_eq!(history.as_of(later).events, after.events);
        history.verify().unwrap();
        let restored: History =
            serde_json::from_str(&serde_json::to_string(&history).unwrap()).unwrap();
        restored.verify().unwrap();
        assert_eq!(restored.as_of(earlier).events, before.events);
    }

    #[test]
    fn refuses_disagreements_between_official_records() {
        let bad_date = CLOSURES.replace("10-Mar-23", "11-Mar-23");
        let received = "2024-11-02T12:00:00Z".parse().unwrap();
        let result = Collection::parse(bad_date.as_bytes(), &bankfind(), received);
        assert!(matches!(result, Err(error) if error.to_string().contains("sources disagree")));
    }
}
