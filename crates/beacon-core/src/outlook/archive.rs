use std::collections::{BTreeMap, BTreeSet};
use std::io::{BufRead, BufReader, Cursor, Read};

use chrono::{DateTime, Datelike, Months, NaiveDate, Utc};
use quick_xml::events::{BytesStart, Event};
use quick_xml::{Reader, name::QName};
use serde::{Deserialize, Serialize};

use super::{HISTORY_FROM, HISTORY_THROUGH, INDICATORS, LAGS};
use crate::{Result, invalid, sha256, valid_sha256};

pub const MAX_WORKBOOK_BYTES: u64 = 5 * 1024 * 1024;
const MAX_SHEET_BYTES: u64 = 64 * 1024 * 1024;

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Indicator {
    Production,
    Housing,
    Payrolls,
}

impl Indicator {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Production => "Industrial production",
            Self::Housing => "Housing starts",
            Self::Payrolls => "Payroll employment",
        }
    }

    pub const fn code(self) -> &'static str {
        match self {
            Self::Production => "IPT",
            Self::Housing => "HSTARTS",
            Self::Payrolls => "EMPLOY",
        }
    }

    pub const fn source(self) -> &'static str {
        match self {
            Self::Production => {
                "https://www.philadelphiafed.org/surveys-and-data/real-time-data-research/ipt"
            }
            Self::Housing => {
                "https://www.philadelphiafed.org/surveys-and-data/real-time-data-research/hstarts"
            }
            Self::Payrolls => {
                "https://www.philadelphiafed.org/surveys-and-data/real-time-data-research/employ"
            }
        }
    }

    pub const fn download(self) -> &'static str {
        match self {
            Self::Production => {
                "https://www.philadelphiafed.org/-/media/FRBP/Assets/Surveys-And-Data/real-time-data/data-files/xlsx/iptMvMd.xlsx?sc_lang=en&hash=71A0CD9AD2C8828F0B041196CBFB7E5E"
            }
            Self::Housing => {
                "https://www.philadelphiafed.org/-/media/FRBP/Assets/Surveys-And-Data/real-time-data/data-files/xlsx/hstartsMvMd.xlsx?sc_lang=en&hash=6C1FAF79B72762F58407ECA0F1AC9244"
            }
            Self::Payrolls => {
                "https://www.philadelphiafed.org/-/media/FRBP/Assets/Surveys-And-Data/real-time-data/data-files/xlsx/employMvMd.xlsx?sc_lang=en&hash=A6D136FEA6973CAB4E1B80A58725AFC1"
            }
        }
    }

    pub const fn source_unit(self) -> &'static str {
        match self {
            Self::Production => "Seasonally adjusted index",
            Self::Housing => "Thousands of housing units, seasonally adjusted",
            Self::Payrolls => "Thousands of employees, seasonally adjusted",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Archive {
    pub indicator: Indicator,
    pub acquired_at: DateTime<Utc>,
    pub workbook_sha256: String,
    pub vintages: Vec<Vintage>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Vintage {
    pub month: NaiveDate,
    /// Levels for months one through thirteen before this archive month.
    pub levels: [Option<f64>; LAGS],
}

impl Archive {
    pub fn sources() -> impl Iterator<Item = Indicator> {
        INDICATORS.into_iter()
    }

    pub fn read(indicator: Indicator, bytes: &[u8], acquired_at: DateTime<Utc>) -> Result<Self> {
        if bytes.len() as u64 > MAX_WORKBOOK_BYTES {
            return Err(invalid("Choose an original workbook under 5 MiB."));
        }
        let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).map_err(xml_error)?;
        let mut label_xml = String::new();
        zip.by_name("xl/sharedStrings.xml")
            .map_err(xml_error)?
            .take(1024 * 1024 + 1)
            .read_to_string(&mut label_xml)
            .map_err(xml_error)?;
        if label_xml.len() > 1024 * 1024 || label_xml.contains("<!DOCTYPE") {
            return Err(invalid("The workbook labels exceed the supported format."));
        }
        let labels: Strings = quick_xml::de::from_str(&label_xml).map_err(xml_error)?;
        let sheet = zip.by_name("xl/worksheets/sheet1.xml").map_err(xml_error)?;
        if sheet.size() > MAX_SHEET_BYTES {
            return Err(invalid("The workbook expands beyond the supported limit."));
        }
        let mut reader = Reader::from_reader(BufReader::new(sheet.take(MAX_SHEET_BYTES + 1)));
        let mut buffer = Vec::new();
        let mut columns = BTreeMap::new();
        let mut dates = BTreeSet::new();
        let mut vintages = Vec::new();
        let mut header = false;
        loop {
            buffer.clear();
            match reader.read_event_into(&mut buffer).map_err(xml_error)? {
                Event::Start(row) if row.name().as_ref() == b"row" => {
                    if header {
                        read_observations(
                            &mut reader,
                            &labels,
                            &columns,
                            &mut dates,
                            &mut vintages,
                        )?;
                    } else {
                        read_header(&mut reader, &labels, indicator, &mut columns, &mut vintages)?;
                        header = true;
                    }
                }
                Event::End(node) if node.name().as_ref() == b"worksheet" => break,
                Event::Eof | Event::DocType(_) => {
                    return Err(invalid(
                        "The workbook worksheet is malformed or incomplete.",
                    ));
                }
                _ => {}
            }
        }
        if reader.buffer_position() > MAX_SHEET_BYTES {
            return Err(invalid("The workbook expands beyond the supported limit."));
        }
        let archive = Self {
            indicator,
            acquired_at,
            workbook_sha256: sha256(bytes),
            vintages,
        };
        archive.verify()?;
        Ok(archive)
    }

    pub(super) fn verify(&self) -> Result<()> {
        let archive_available = HISTORY_THROUGH
            .checked_add_months(Months::new(1))
            .and_then(|month| month.pred_opt())
            .expect("known archive month");
        if !valid_sha256(&self.workbook_sha256)
            || self.acquired_at.date_naive() < archive_available
            || self.vintages.is_empty()
            || self.vintages.len() > 274
            || self
                .vintages
                .windows(2)
                .any(|pair| pair[0].month >= pair[1].month)
            || self.vintages.iter().any(|row| {
                row.month.day() != 1
                    || !(HISTORY_FROM..=HISTORY_THROUGH).contains(&row.month)
                    || row
                        .levels
                        .iter()
                        .flatten()
                        .any(|level| !(1.0e-9..=1.0e12).contains(level))
            })
        {
            return Err(invalid(format!(
                "The {} archive has invalid dates, levels or receipt.",
                self.indicator.label()
            )));
        }
        Ok(())
    }
}

#[derive(Deserialize)]
struct Strings {
    #[serde(rename = "si")]
    labels: Vec<Label>,
}

#[derive(Deserialize)]
struct Label {
    #[serde(rename = "t")]
    text: String,
}

fn read_header(
    reader: &mut Reader<impl BufRead>,
    labels: &Strings,
    indicator: Indicator,
    columns: &mut BTreeMap<usize, usize>,
    vintages: &mut Vec<Vintage>,
) -> Result<()> {
    let mut buffer = Vec::new();
    let mut cell_buffer = Vec::new();
    let mut saw_date = false;
    let mut previous = None;
    loop {
        buffer.clear();
        match reader.read_event_into(&mut buffer).map_err(xml_error)? {
            Event::Start(node) if node.name().as_ref() == b"c" => {
                let (column, shared) = header(&node)?;
                if previous.is_some_and(|before| before >= column) {
                    return Err(invalid(
                        "The workbook has a repeated or out-of-order column.",
                    ));
                }
                previous = Some(column);
                let label = value(reader, labels, shared, &mut cell_buffer)?;
                if column == 0 {
                    saw_date = label == "DATE";
                } else {
                    let month = archive_month(&label, indicator)?;
                    if (HISTORY_FROM..=HISTORY_THROUGH).contains(&month) {
                        columns.insert(column, vintages.len());
                        vintages.push(Vintage {
                            month,
                            levels: [None; LAGS],
                        });
                    }
                }
            }
            Event::End(node) if node.name().as_ref() == b"row" => break,
            Event::Eof => return Err(invalid("The workbook ended inside its header.")),
            _ => {}
        }
    }
    if !saw_date || columns.is_empty() {
        return Err(invalid(format!(
            "Choose the original monthly {} workbook.",
            indicator.label()
        )));
    }
    Ok(())
}

fn read_observations(
    reader: &mut Reader<impl BufRead>,
    labels: &Strings,
    columns: &BTreeMap<usize, usize>,
    dates: &mut BTreeSet<NaiveDate>,
    vintages: &mut [Vintage],
) -> Result<()> {
    let mut buffer = Vec::new();
    let mut cell_buffer = Vec::new();
    let mut period = None;
    let mut previous = None;
    loop {
        buffer.clear();
        match reader.read_event_into(&mut buffer).map_err(xml_error)? {
            Event::Start(node) if node.name().as_ref() == b"c" => {
                let (column, shared) = header(&node)?;
                if previous.is_some_and(|before| before >= column) {
                    return Err(invalid(
                        "The workbook has a repeated or out-of-order observation cell.",
                    ));
                }
                previous = Some(column);
                if column == 0 {
                    let label = value(reader, labels, shared, &mut cell_buffer)?;
                    let date = observation_month(&label)?;
                    let first = vintages[0].month;
                    let last = vintages[vintages.len() - 1].month;
                    if months_between(date, first) > LAGS as i32 || date >= last {
                        reader
                            .read_to_end_into(QName(b"row"), &mut cell_buffer)
                            .map_err(xml_error)?;
                        return Ok(());
                    }
                    if !dates.insert(date) {
                        return Err(invalid("The workbook repeats an observation month."));
                    }
                    period = Some(date);
                    continue;
                }
                if let (Some(date), Some(index)) = (period, columns.get(&column)) {
                    let vintage = &mut vintages[*index];
                    let lag = months_between(date, vintage.month);
                    if (1..=LAGS as i32).contains(&lag) {
                        let content = value(reader, labels, shared, &mut cell_buffer)?;
                        vintage.levels[lag as usize - 1] = match content.as_str() {
                            "" | "#N/A" => None,
                            number => Some(number.parse().map_err(xml_error)?),
                        };
                        continue;
                    }
                }
                reader
                    .read_to_end_into(QName(b"c"), &mut cell_buffer)
                    .map_err(xml_error)?;
            }
            Event::End(node) if node.name().as_ref() == b"row" => return Ok(()),
            Event::Eof => return Err(invalid("The workbook ended inside an observation row.")),
            _ => {}
        }
    }
}

fn header(node: &BytesStart<'_>) -> Result<(usize, bool)> {
    let mut column = None;
    let mut shared = false;
    for attr in node.attributes() {
        let attr = attr.map_err(xml_error)?;
        if attr.key.as_ref() == b"t" {
            shared = attr.value.as_ref() == b"s";
        }
        if attr.key.as_ref() == b"r" {
            let letters = attr
                .value
                .iter()
                .take_while(|byte| byte.is_ascii_uppercase());
            let index = letters.fold(0usize, |index, byte| {
                index
                    .saturating_mul(26)
                    .saturating_add(usize::from(byte - b'A') + 1)
            });
            column = index.checked_sub(1).filter(|index| *index < 16_384);
        }
    }
    Ok((
        column.ok_or_else(|| invalid("A worksheet cell has no readable address."))?,
        shared,
    ))
}

fn value(
    reader: &mut Reader<impl BufRead>,
    labels: &Strings,
    shared: bool,
    buffer: &mut Vec<u8>,
) -> Result<String> {
    let mut result = String::new();
    let mut cached = false;
    loop {
        buffer.clear();
        match reader.read_event_into(buffer).map_err(xml_error)? {
            Event::Start(node) if node.name().as_ref() == b"v" => cached = true,
            Event::End(node) if node.name().as_ref() == b"v" => cached = false,
            Event::Text(text) if cached => {
                let content = text.decode().map_err(xml_error)?;
                if content.trim().is_empty() {
                    continue;
                }
                result = if shared {
                    let index = content.parse::<usize>().map_err(xml_error)?;
                    labels
                        .labels
                        .get(index)
                        .ok_or_else(|| invalid("An archive label index is invalid."))?
                        .text
                        .clone()
                } else {
                    content.into_owned()
                };
            }
            Event::End(node) if node.name().as_ref() == b"c" => return Ok(result),
            Event::Eof => return Err(invalid("The workbook ended inside a cell.")),
            _ => {}
        }
    }
}

pub(super) fn months_between(from: NaiveDate, to: NaiveDate) -> i32 {
    (to.year() - from.year()) * 12 + to.month() as i32 - from.month() as i32
}

fn archive_month(label: &str, indicator: Indicator) -> Result<NaiveDate> {
    let (year, month) = label
        .strip_prefix(indicator.code())
        .and_then(|text| text.split_once('M'))
        .filter(|(year, _)| year.len() == 2)
        .ok_or_else(|| {
            invalid(format!(
                "Choose the monthly {} workbook.",
                indicator.label()
            ))
        })?;
    let yr: i32 = year.parse().map_err(xml_error)?;
    if !(0..100).contains(&yr) {
        return Err(invalid("An archive month has an invalid year."));
    }
    let century = if yr >= 50 { 1900 } else { 2000 };
    NaiveDate::from_ymd_opt(century + yr, month.parse().map_err(xml_error)?, 1)
        .ok_or_else(|| invalid("An archive month is invalid."))
}

fn observation_month(label: &str) -> Result<NaiveDate> {
    let (year, month) = label
        .split_once(':')
        .ok_or_else(|| invalid("An observation month is missing."))?;
    NaiveDate::from_ymd_opt(
        year.parse().map_err(xml_error)?,
        month.parse().map_err(xml_error)?,
        1,
    )
    .ok_or_else(|| invalid("An observation month is invalid."))
}

fn xml_error(_: impl std::fmt::Display) -> crate::Error {
    invalid("The original monthly worksheet could not be read.")
}
