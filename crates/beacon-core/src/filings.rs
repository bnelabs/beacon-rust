use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::str::FromStr;

use chrono::{DateTime, NaiveDate, Utc};
use serde::{Deserialize, Deserializer, Serialize, de};

use crate::{Error, Result, invalid, sha256, valid_sha256};

pub const MAX_BYTES: usize = 2 * 1024 * 1024;
pub const GUIDE_URL: &str =
    "https://www.sec.gov/search-filings/edgar-application-programming-interfaces";
const SUBMISSIONS: &str = "https://data.sec.gov/submissions";
const MAX_ROWS: usize = 10_000;

#[derive(Clone, Copy, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(try_from = "u64", into = "u64")]
pub struct Cik(u64);

impl TryFrom<u64> for Cik {
    type Error = Error;

    fn try_from(value: u64) -> Result<Self> {
        if (1..10_000_000_000).contains(&value) {
            Ok(Self(value))
        } else {
            Err(invalid("Enter a company CIK with one to ten digits."))
        }
    }
}

impl From<Cik> for u64 {
    fn from(cik: Cik) -> Self {
        cik.0
    }
}

impl FromStr for Cik {
    type Err = Error;

    fn from_str(value: &str) -> Result<Self> {
        let value = value.trim();
        if value.is_empty() || value.len() > 10 || !value.bytes().all(|b| b.is_ascii_digit()) {
            return Err(invalid("Enter a company CIK with one to ten digits."));
        }
        Self::try_from(value.parse::<u64>().expect("at most ten digits"))
    }
}

impl fmt::Display for Cik {
    fn fmt(&self, output: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(&self.0, output)
    }
}

impl Cik {
    pub fn submissions_url(self) -> String {
        format!("{SUBMISSIONS}/CIK{:010}.json", self.0)
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Origin {
    OfficialDownload,
    ImportedFile,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Filing {
    pub accession: String,
    pub form: String,
    pub filed_on: NaiveDate,
    pub period_end: Option<NaiveDate>,
    /// EDGAR's reported acceptance. Public dissemination can occur later.
    pub accepted_at: Option<DateTime<Utc>>,
}

impl Filing {
    fn validate(&self, seen: DateTime<Utc>) -> Result<()> {
        if !accession_is_valid(&self.accession)
            || !supported_form(&self.form)
            || self.filed_on > seen.date_naive()
            || self.period_end.is_some_and(|date| date > self.filed_on)
            || self.accepted_at.is_some_and(|date| date > seen)
        {
            return Err(invalid("A filing has an invalid accession, form, or date."));
        }
        Ok(())
    }

    fn index_url(&self, cik: Cik) -> String {
        let folder = self.accession.replace('-', "");
        format!(
            "https://www.sec.gov/Archives/edgar/data/{cik}/{folder}/{}-index.htm",
            self.accession
        )
    }
}

fn accession_is_valid(value: &str) -> bool {
    value.len() == 20
        && value.bytes().enumerate().all(|(index, byte)| {
            if matches!(index, 10 | 13) {
                byte == b'-'
            } else {
                byte.is_ascii_digit()
            }
        })
}

fn supported_form(form: &str) -> bool {
    matches!(
        form.strip_suffix("/A").unwrap_or(form),
        "10-K" | "10-Q" | "8-K" | "20-F" | "40-F" | "6-K" | "13F-HR" | "13F-NT"
    )
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Block {
    pub name: String,
    pub from: NaiveDate,
    pub through: NaiveDate,
    pub row_count: usize,
}

impl Block {
    fn validate(&self, cik: Cik) -> Result<()> {
        let number = self
            .name
            .strip_prefix(&format!("CIK{:010}-submissions-", cik.0))
            .and_then(|name| name.strip_suffix(".json"));
        if number.is_none_or(|number| {
            number.is_empty() || number.len() > 8 || !number.bytes().all(|b| b.is_ascii_digit())
        }) || self.from > self.through
            || !(1..=MAX_ROWS).contains(&self.row_count)
        {
            return Err(invalid("EDGAR declared an invalid older filings file."));
        }
        Ok(())
    }

    fn url(&self) -> String {
        format!("{SUBMISSIONS}/{}", self.name)
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
struct Profile {
    name: String,
    blocks: Vec<Block>,
}

impl Profile {
    fn validate(&self, cik: Cik) -> Result<()> {
        if self.name.trim().is_empty()
            || self.name.len() > 256
            || self.name.chars().any(char::is_control)
            || self.blocks.len() > 256
        {
            return Err(invalid(
                "EDGAR returned an invalid company name or file list.",
            ));
        }
        let mut names = BTreeSet::new();
        for block in &self.blocks {
            block.validate(cik)?;
            if !names.insert(&block.name) {
                return Err(invalid("EDGAR listed an older filings file twice."));
            }
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Receipt {
    pub first_seen_at: DateTime<Utc>,
    pub origin: Origin,
    pub response_sha256: String,
    pub file: Option<String>,
    pub source_rows: usize,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
struct SavedFiling {
    filing: Filing,
    receipt: usize,
}

#[derive(Debug, Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct CompanyHistory {
    #[serde(deserialize_with = "decimal_keys")]
    profiles: BTreeMap<usize, Profile>,
    reports: BTreeMap<String, Vec<SavedFiling>>,
    receipts: Vec<Receipt>,
}

#[derive(Debug, Default, Deserialize, Serialize)]
#[serde(transparent)]
pub struct History(#[serde(deserialize_with = "decimal_keys")] BTreeMap<Cik, CompanyHistory>);

// A JSON object stores its keys as text, including inside tagged commands.
fn decimal_keys<'de, D, K, V>(deserializer: D) -> std::result::Result<BTreeMap<K, V>, D::Error>
where
    D: Deserializer<'de>,
    K: FromStr + Ord + fmt::Display,
    K::Err: fmt::Display,
    V: Deserialize<'de>,
{
    BTreeMap::<String, V>::deserialize(deserializer)?
        .into_iter()
        .map(|(text, value)| {
            let key: K = text.parse().map_err(de::Error::custom)?;
            if key.to_string() != text {
                return Err(de::Error::custom(
                    "Invalid decimal key in saved EDGAR history.",
                ));
            }
            Ok((key, value))
        })
        .collect()
}

#[derive(Debug, Serialize)]
pub struct Company {
    pub cik: Cik,
    pub name: String,
    pub submissions_url: String,
}

#[derive(Debug, Serialize)]
pub struct KnownFiling {
    pub filing: Filing,
    pub receipt: Receipt,
    pub index_url: String,
}

#[derive(Debug, Serialize)]
pub struct OlderFile {
    pub block: Block,
    pub url: String,
    pub saved: bool,
}

#[derive(Debug, Serialize)]
pub struct View {
    pub known_by: DateTime<Utc>,
    pub companies: Vec<Company>,
    pub selected: Option<Cik>,
    pub filings: Vec<KnownFiling>,
    pub older_files: Vec<OlderFile>,
}

#[derive(Debug, Serialize)]
pub struct Imported {
    pub company: Cik,
    pub added_or_revised: usize,
    pub source_rows: usize,
    pub receipt: Receipt,
}

impl History {
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn import_recent(
        &mut self,
        bytes: &[u8],
        expected: Option<Cik>,
        origin: Origin,
        seen: DateTime<Utc>,
    ) -> Result<Imported> {
        check_bytes(bytes)?;
        let response: RawRecent = serde_json::from_slice(bytes)?;
        let cik = response.cik.parse()?;
        if expected.is_some_and(|expected| expected != cik) {
            return Err(invalid("The EDGAR file belongs to a different company."));
        }
        if response.entity_type.as_deref() == Some("individual") {
            return Err(invalid("Choose a corporate issuer in EDGAR."));
        }
        let profile = Profile {
            name: response.name,
            blocks: response
                .filings
                .files
                .into_iter()
                .map(Block::from)
                .collect(),
        };
        profile.validate(cik)?;
        let (source_rows, rows) = response.filings.recent.check(seen, None)?;
        self.save(
            cik,
            Some(profile),
            rows,
            Receipt {
                first_seen_at: seen,
                origin,
                response_sha256: sha256(bytes),
                file: None,
                source_rows,
            },
        )
    }

    pub fn older_file_url(&self, cik: Cik, file: &str) -> Result<String> {
        Ok(self.older_block(cik, file)?.url())
    }

    pub fn import_older(
        &mut self,
        cik: Cik,
        file: &str,
        bytes: &[u8],
        origin: Origin,
        seen: DateTime<Utc>,
    ) -> Result<Imported> {
        check_bytes(bytes)?;
        let block = self.older_block(cik, file)?;
        let columns: Columns = serde_json::from_slice(bytes)?;
        let (source_rows, rows) = columns.check(seen, Some(block))?;
        self.save(
            cik,
            None,
            rows,
            Receipt {
                first_seen_at: seen,
                origin,
                response_sha256: sha256(bytes),
                file: Some(file.to_owned()),
                source_rows,
            },
        )
    }

    fn older_block(&self, cik: Cik, file: &str) -> Result<&Block> {
        self.0
            .get(&cik)
            .and_then(|history| history.profiles.last_key_value())
            .and_then(|(_, profile)| profile.blocks.iter().find(|block| block.name == file))
            .ok_or_else(|| {
                invalid("Open the company's main EDGAR file before adding a listed older file.")
            })
    }

    fn save(
        &mut self,
        cik: Cik,
        profile: Option<Profile>,
        rows: Vec<Filing>,
        receipt: Receipt,
    ) -> Result<Imported> {
        let history = self.0.entry(cik).or_default();
        if let Some(previous) = history.receipts.iter().find(|previous| {
            previous.file == receipt.file && previous.response_sha256 == receipt.response_sha256
        }) {
            return Ok(Imported {
                company: cik,
                added_or_revised: 0,
                source_rows: previous.source_rows,
                receipt: previous.clone(),
            });
        }
        if history
            .receipts
            .last()
            .is_some_and(|previous| previous.first_seen_at >= receipt.first_seen_at)
        {
            return Err(invalid(
                "A newer EDGAR file has already been saved for this company.",
            ));
        }
        let index = history.receipts.len();
        if let Some(profile) = profile
            && history
                .profiles
                .last_key_value()
                .is_none_or(|(_, saved)| saved != &profile)
        {
            history.profiles.insert(index, profile);
        }
        let mut added = 0;
        for filing in rows {
            let revisions = history.reports.entry(filing.accession.clone()).or_default();
            if revisions
                .last()
                .is_none_or(|previous| previous.filing != filing)
            {
                revisions.push(SavedFiling {
                    filing,
                    receipt: index,
                });
                added += 1;
            }
        }
        history.receipts.push(receipt.clone());
        Ok(Imported {
            company: cik,
            added_or_revised: added,
            source_rows: receipt.source_rows,
            receipt,
        })
    }

    pub fn as_of(&self, requested: Option<Cik>, cutoff: DateTime<Utc>) -> View {
        let mut companies = Vec::new();
        for (&cik, history) in &self.0 {
            let available = history.available(cutoff);
            if let Some((_, profile)) = history.profiles.range(..available).next_back() {
                companies.push(Company {
                    cik,
                    name: profile.name.clone(),
                    submissions_url: cik.submissions_url(),
                });
            }
        }
        let selected = requested.or_else(|| companies.first().map(|company| company.cik));
        let mut filings = Vec::new();
        let mut older_files = Vec::new();
        if let Some(cik) = selected
            && let Some(history) = self.0.get(&cik)
        {
            let available = history.available(cutoff);
            if let Some((_, profile)) = history.profiles.range(..available).next_back() {
                older_files.extend(profile.blocks.iter().map(|block| {
                    OlderFile {
                        block: block.clone(),
                        url: block.url(),
                        saved: history.receipts[..available]
                            .iter()
                            .any(|receipt| receipt.file.as_deref() == Some(block.name.as_str())),
                    }
                }));
            }
            for series in history.reports.values() {
                if let Some(saved) = series.iter().rev().find(|saved| saved.receipt < available) {
                    filings.push(KnownFiling {
                        index_url: saved.filing.index_url(cik),
                        filing: saved.filing.clone(),
                        receipt: history.receipts[saved.receipt].clone(),
                    });
                }
            }
            filings.sort_unstable_by(|a, b| {
                b.filing
                    .filed_on
                    .cmp(&a.filing.filed_on)
                    .then_with(|| a.filing.accession.cmp(&b.filing.accession))
            });
        }
        View {
            known_by: cutoff,
            companies,
            selected,
            filings,
            older_files,
        }
    }

    pub(crate) fn validate_stored(&self) -> Result<()> {
        for (&cik, history) in &self.0 {
            history.validate(cik)?;
        }
        Ok(())
    }
}

impl CompanyHistory {
    fn available(&self, cutoff: DateTime<Utc>) -> usize {
        self.receipts
            .partition_point(|receipt| receipt.first_seen_at <= cutoff)
    }

    fn validate(&self, cik: Cik) -> Result<()> {
        if self
            .profiles
            .first_key_value()
            .map(|(&position, _)| position)
            != Some(0)
            || self
                .receipts
                .windows(2)
                .any(|pair| pair[0].first_seen_at >= pair[1].first_seen_at)
        {
            return Err(invalid(
                "The saved filings are missing their original receipt order.",
            ));
        }
        let mut sources = BTreeSet::new();
        for (index, receipt) in self.receipts.iter().enumerate() {
            if !valid_sha256(&receipt.response_sha256)
                || receipt.source_rows > MAX_ROWS
                || !sources.insert((&receipt.file, &receipt.response_sha256))
            {
                return Err(invalid("A saved EDGAR receipt is invalid or duplicated."));
            }
            if let Some(file) = &receipt.file {
                let listed =
                    self.profiles
                        .range(..index)
                        .next_back()
                        .is_some_and(|(_, profile)| {
                            profile.blocks.iter().any(|block| {
                                &block.name == file && block.row_count == receipt.source_rows
                            })
                        });
                if !listed {
                    return Err(invalid("A saved EDGAR receipt has an unlisted file."));
                }
            }
        }
        for (&index, profile) in &self.profiles {
            profile.validate(cik)?;
            if self
                .receipts
                .get(index)
                .is_none_or(|receipt| receipt.file.is_some())
            {
                return Err(invalid("The company profile is missing its EDGAR receipt."));
            }
        }
        for (accession, revisions) in &self.reports {
            if revisions.is_empty()
                || revisions.windows(2).any(|pair| {
                    pair[0].receipt >= pair[1].receipt || pair[0].filing == pair[1].filing
                })
            {
                return Err(invalid("A saved filing has invalid revisions."));
            }
            for saved in revisions {
                let receipt = self
                    .receipts
                    .get(saved.receipt)
                    .ok_or_else(|| invalid("A saved filing is missing its EDGAR receipt."))?;
                if &saved.filing.accession != accession {
                    return Err(invalid("A saved filing disagrees with its accession."));
                }
                saved.filing.validate(receipt.first_seen_at)?;
            }
        }
        Ok(())
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawRecent {
    cik: String,
    name: String,
    entity_type: Option<String>,
    filings: RawFilings,
}

#[derive(Deserialize)]
struct RawFilings {
    recent: Columns,
    #[serde(default)]
    files: Vec<RawBlock>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawBlock {
    name: String,
    filing_from: NaiveDate,
    filing_to: NaiveDate,
    filing_count: usize,
}

impl From<RawBlock> for Block {
    fn from(raw: RawBlock) -> Self {
        Self {
            name: raw.name,
            from: raw.filing_from,
            through: raw.filing_to,
            row_count: raw.filing_count,
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Columns {
    accession_number: Vec<String>,
    #[serde(alias = "filed")]
    filing_date: Vec<NaiveDate>,
    form: Vec<String>,
    report_date: Option<Vec<Option<String>>>,
    acceptance_date_time: Option<Vec<Option<String>>>,
}

impl Columns {
    fn check(self, seen: DateTime<Utc>, block: Option<&Block>) -> Result<(usize, Vec<Filing>)> {
        let count = self.accession_number.len();
        if count > MAX_ROWS
            || count != self.filing_date.len()
            || count != self.form.len()
            || self
                .report_date
                .as_ref()
                .is_some_and(|column| column.len() != count)
            || self
                .acceptance_date_time
                .as_ref()
                .is_some_and(|column| column.len() != count)
        {
            return Err(invalid(
                "EDGAR filing columns have unequal lengths or too many rows.",
            ));
        }
        if let Some(block) = block
            && (count != block.row_count
                || self
                    .filing_date
                    .iter()
                    .any(|date| !(block.from..=block.through).contains(date)))
        {
            return Err(invalid(
                "The older EDGAR file disagrees with its declared dates or count.",
            ));
        }
        let mut rows = Vec::new();
        let mut accessions = BTreeSet::new();
        for (index, form) in self.form.into_iter().enumerate() {
            if !supported_form(&form) {
                continue;
            }
            let filing = Filing {
                accession: self.accession_number[index].clone(),
                form,
                filed_on: self.filing_date[index],
                period_end: optional_text(&self.report_date, index)
                    .map(str::parse)
                    .transpose()
                    .map_err(|_| invalid("EDGAR reported an invalid period end."))?,
                accepted_at: optional_text(&self.acceptance_date_time, index)
                    .map(DateTime::parse_from_rfc3339)
                    .transpose()
                    .map_err(|_| invalid("EDGAR reported an invalid acceptance time."))?
                    .map(|instant| instant.to_utc()),
            };
            filing.validate(seen)?;
            if !accessions.insert(filing.accession.clone()) {
                return Err(invalid("An EDGAR file repeats an accession."));
            }
            rows.push(filing);
        }
        Ok((count, rows))
    }
}

fn optional_text(column: &Option<Vec<Option<String>>>, index: usize) -> Option<&str> {
    column
        .as_ref()?
        .get(index)?
        .as_deref()
        .filter(|text| !text.is_empty())
}

fn check_bytes(bytes: &[u8]) -> Result<()> {
    if bytes.is_empty() || bytes.len() > MAX_BYTES {
        return Err(invalid("Choose a nonempty EDGAR JSON file under 2 MiB."));
    }
    Ok(())
}
