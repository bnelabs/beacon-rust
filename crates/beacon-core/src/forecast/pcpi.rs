use std::collections::BTreeMap;
use std::io::{Cursor, Read};

use chrono::{DateTime, Months, NaiveDate, Utc};
use quick_xml::{
    Reader,
    events::{BytesStart, Event},
    name::QName,
};
use serde::Deserialize;

use super::{HISTORY_MONTHS, Input, Observation, Vintage};
use crate::model::{Cadence, Series};
use crate::{DataKind, Result, Unit, invalid, sha256};

const SOURCE: &str =
    "https://www.philadelphiafed.org/surveys-and-data/real-time-data-research/pcpi";
const MAX_WORKBOOK: usize = 5 * 1024 * 1024;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Windows {
    pub calibration_from: NaiveDate,
    pub calibration_through: NaiveDate,
    pub evaluation_from: NaiveDate,
    pub evaluation_through: NaiveDate,
}

pub fn prepare(workbook: &[u8], received: DateTime<Utc>, windows: Windows) -> Result<Input> {
    if workbook.len() > MAX_WORKBOOK {
        return Err(invalid("Choose a PCPI workbook no larger than 5 MiB."));
    }
    let mut zip = zip::ZipArchive::new(Cursor::new(workbook))
        .map_err(|_| invalid("The PCPI workbook could not be opened."))?;
    let strings = read_entry(&mut zip, "xl/sharedStrings.xml", 1024 * 1024)?;
    let strings: StringTable = quick_xml::de::from_str(&strings)
        .map_err(|_| invalid("The workbook labels could not be read."))?;
    let xml = read_entry(&mut zip, "xl/worksheets/sheet1.xml", 24 * 1024 * 1024)?;
    let mut reader = Reader::from_str(&xml);
    let mut header = true;
    let mut targets = BTreeMap::new();
    let mut vintages: Vec<Vintage> = Vec::new();
    let first_archive = windows.calibration_from;
    let last_archive = windows
        .evaluation_through
        .checked_add_months(Months::new(1))
        .ok_or_else(|| invalid("The evaluation cutoff is outside the supported calendar."))?;
    let first_month = first_archive
        .checked_sub_months(Months::new(HISTORY_MONTHS as u32))
        .ok_or_else(|| invalid("The calibration cutoff is outside the supported calendar."))?;

    loop {
        match reader.read_event().map_err(xml_error)? {
            Event::Start(node) if node.local_name().as_ref() == b"row" => {
                let cells = read_row(
                    &mut reader,
                    &strings,
                    if header { None } else { Some(&targets) },
                )?;
                if header {
                    header = false;
                    if cells
                        .first()
                        .is_none_or(|(column, value)| *column != 0 || value != "DATE")
                    {
                        return Err(invalid(
                            "Choose the Philadelphia Fed PCPI monthly workbook.",
                        ));
                    }
                    for (column, label) in cells.iter().skip(1) {
                        let month = archive_label(label)?;
                        if (first_archive..=last_archive).contains(&month) {
                            targets.insert(*column, vintages.len());
                            vintages.push(Vintage {
                                month,
                                observations: Vec::new(),
                            });
                        }
                    }
                    continue;
                }
                if let Some((0, label)) = cells.first() {
                    let month = observation_label(label)?;
                    if !(first_month..=windows.evaluation_through).contains(&month) {
                        continue;
                    }
                    for (column, content) in cells.into_iter().skip(1) {
                        let index = targets
                            .get(&column)
                            .ok_or_else(|| invalid("A PCPI row has an unexpected column."))?;
                        let vintage = &mut vintages[*index];
                        if month >= vintage.month {
                            continue;
                        }
                        let value = match content.as_str() {
                            "#N/A" | "" => None,
                            text => Some(
                                text.parse()
                                    .map_err(|_| invalid("A PCPI value is not numeric."))?,
                            ),
                        };
                        vintage.observations.push(Observation { month, value });
                    }
                }
            }
            Event::Eof => break,
            _ => {}
        }
    }
    if vintages.is_empty() {
        return Err(invalid(
            "The workbook has no PCPI archives for the selected dates.",
        ));
    }
    Ok(Input {
        schema_version: 1,
        series: Series {
            provider: "Federal Reserve Bank of Philadelphia".into(),
            series_key: "RTDSM.PCPI".into(),
            unit: Unit::Index,
            cadence: Cadence::Monthly,
            source: SOURCE.into(),
            terms: "Seasonally adjusted monthly index levels from the published RTDSM archive."
                .into(),
        },
        data_kind: DataKind::Reported,
        source_sha256: sha256(workbook),
        collected_at: received,
        calibration_from: windows.calibration_from,
        calibration_through: windows.calibration_through,
        evaluation_from: windows.evaluation_from,
        evaluation_through: windows.evaluation_through,
        vintages,
    })
}

#[derive(Deserialize)]
struct StringTable {
    #[serde(rename = "si")]
    strings: Vec<Label>,
}

#[derive(Deserialize)]
struct Label {
    #[serde(rename = "t")]
    text: String,
}

fn read_entry(zip: &mut zip::ZipArchive<Cursor<&[u8]>>, name: &str, limit: u64) -> Result<String> {
    let entry = zip
        .by_name(name)
        .map_err(|_| invalid("The workbook is missing its original PCPI worksheet or labels."))?;
    if entry.size() > limit {
        return Err(invalid("The workbook expands beyond the supported size."));
    }
    let mut text = String::new();
    entry
        .take(limit + 1)
        .read_to_string(&mut text)
        .map_err(xml_error)?;
    if text.len() as u64 > limit || text.contains("<!DOCTYPE") {
        return Err(invalid(
            "The workbook contains an unsupported XML document.",
        ));
    }
    Ok(text)
}

fn read_row(
    reader: &mut Reader<&[u8]>,
    strings: &StringTable,
    targets: Option<&BTreeMap<usize, usize>>,
) -> Result<Vec<(usize, String)>> {
    let mut cells = Vec::new();
    loop {
        match reader.read_event().map_err(xml_error)? {
            Event::Start(node) if node.local_name().as_ref() == b"c" => {
                let (column, shared) = cell_header(&node)?;
                if column != 0 && targets.is_some_and(|items| !items.contains_key(&column)) {
                    reader.read_to_end(QName(b"c")).map_err(xml_error)?;
                    continue;
                }
                let mut value = String::new();
                loop {
                    match reader.read_event().map_err(xml_error)? {
                        Event::Start(tag) if tag.local_name().as_ref() == b"v" => {
                            let raw = reader.read_text(QName(b"v")).map_err(xml_error)?;
                            let content = raw.decode().map_err(xml_error)?;
                            if shared {
                                let index = content.parse::<usize>().map_err(xml_error)?;
                                value = strings
                                    .strings
                                    .get(index)
                                    .ok_or_else(|| {
                                        invalid("A worksheet label has an invalid index.")
                                    })?
                                    .text
                                    .clone();
                            } else {
                                value = content.into_owned();
                            }
                        }
                        Event::End(tag) if tag.local_name().as_ref() == b"c" => break,
                        Event::Eof => {
                            return Err(invalid("The PCPI worksheet ended inside a cell."));
                        }
                        _ => {}
                    }
                }
                cells.push((column, value));
            }
            Event::End(node) if node.local_name().as_ref() == b"row" => return Ok(cells),
            Event::Eof => return Err(invalid("The PCPI worksheet ended inside a row.")),
            _ => {}
        }
    }
}

fn cell_header(node: &BytesStart<'_>) -> Result<(usize, bool)> {
    let mut column = None;
    let mut shared = false;
    for attr in node.attributes() {
        let attr = attr.map_err(xml_error)?;
        match attr.key.as_ref() {
            b"r" => {
                let letters = attr
                    .value
                    .iter()
                    .take_while(|byte| byte.is_ascii_uppercase());
                let col = letters.fold(0usize, |index, byte| {
                    index
                        .saturating_mul(26)
                        .saturating_add(usize::from(byte - b'A') + 1)
                });
                column = col.checked_sub(1).filter(|&index| index < 16_384);
            }
            b"t" => shared = attr.value.as_ref() == b"s",
            _ => {}
        }
    }
    Ok((
        column.ok_or_else(|| invalid("A PCPI cell has no readable column address."))?,
        shared,
    ))
}

fn archive_label(label: &str) -> Result<NaiveDate> {
    let Some((year, month)) = label
        .strip_prefix("PCPI")
        .and_then(|text| text.split_once('M'))
    else {
        return Err(invalid(
            "The workbook column does not identify a PCPI monthly vintage.",
        ));
    };
    let year: i32 = year.parse().map_err(xml_error)?;
    let century = if year >= 98 { 1900 } else { 2000 };
    if !(0..100).contains(&year) {
        return Err(invalid(
            "The PCPI vintage year needs its original two-digit label.",
        ));
    }
    NaiveDate::from_ymd_opt(century + year, month.parse().map_err(xml_error)?, 1)
        .ok_or_else(|| invalid("The PCPI vintage month is invalid."))
}

fn observation_label(label: &str) -> Result<NaiveDate> {
    let (year, month) = label
        .split_once(':')
        .ok_or_else(|| invalid("A PCPI observation month is missing."))?;
    NaiveDate::from_ymd_opt(
        year.parse().map_err(xml_error)?,
        month.parse().map_err(xml_error)?,
        1,
    )
    .ok_or_else(|| invalid("A PCPI observation month is invalid."))
}

fn xml_error(_: impl std::fmt::Display) -> crate::Error {
    invalid("A value in the original PCPI workbook could not be read.")
}
