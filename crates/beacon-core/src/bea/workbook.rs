use super::{MAX_RELEASES, MAX_WORKBOOK_BYTES, Note, Release, Stage, quarter_number};
use crate::{Result, invalid};
use chrono::NaiveDate;
use quick_xml::{Reader, events::Event};
use serde::Deserialize;
use std::io::{Cursor, Read};

const TITLE: &str = "Vintage History of Quarterly Gross Domestic Product (GDP) and Gross Domestic Income (GDI) Estimates";
const HEADERS: [[&str; 7]; 3] = [
    ["", "", "", "", "Percent Change", "", ""],
    [
        "",
        "Vintage",
        "Billions of Current Dollars",
        "",
        "from Preceding Period",
        "",
        "",
    ],
    ["", "", "GDP", "GDI", "Real GDP", "Real GDI", "Release Date"],
];

#[derive(Deserialize)]
struct Strings {
    #[serde(rename = "si", default)]
    entries: Vec<Label>,
}

#[derive(Deserialize)]
struct Label {
    #[serde(rename = "t")]
    text: String,
}

#[derive(Deserialize)]
struct Relationships {
    #[serde(rename = "Relationship")]
    entries: Vec<Relationship>,
}

#[derive(Deserialize)]
struct Relationship {
    #[serde(rename = "@Id")]
    id: String,
    #[serde(rename = "@Target")]
    target: String,
    #[serde(rename = "@Type")]
    kind: String,
}

#[derive(Deserialize)]
struct Sheet {
    #[serde(rename = "sheetData")]
    data: SheetData,
}

#[derive(Deserialize)]
struct SheetData {
    #[serde(rename = "row", default)]
    rows: Vec<Row>,
}

#[derive(Deserialize)]
struct Row {
    #[serde(rename = "@r")]
    number: usize,
    #[serde(rename = "c", default)]
    cells: Vec<Cell>,
}

#[derive(Deserialize)]
struct Cell {
    #[serde(rename = "@r")]
    address: String,
    #[serde(rename = "@t", default)]
    kind: String,
    #[serde(rename = "v", default)]
    value: Option<String>,
    #[serde(rename = "is", default)]
    inline: Option<Label>,
}

pub(super) fn read(bytes: &[u8]) -> Result<(NaiveDate, Vec<Release>)> {
    if bytes.len() > MAX_WORKBOOK_BYTES {
        return Err(invalid("Choose a BEA workbook of at most 512 KiB."));
    }
    let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).map_err(format_error)?;
    if zip.len() > 64 {
        return Err(invalid("The BEA workbook has too many files."));
    }

    let metadata = read_entry(&mut zip, "xl/workbook.xml", 64 * 1024)?;
    let relationship_doc = read_entry(&mut zip, "xl/_rels/workbook.xml.rels", 64 * 1024)?;
    let relationships: Relationships =
        quick_xml::de::from_str(&relationship_doc).map_err(format_error)?;
    let selected = sheet_id(&metadata)?;
    let target = relationships
        .entries
        .iter()
        .find(|entry| entry.id == selected && entry.kind.ends_with("/worksheet"))
        .ok_or_else(|| invalid("The BEA workbook lacks its Vintage History worksheet."))?;
    let path = target.target.strip_prefix("/xl/").unwrap_or(&target.target);
    if !path
        .strip_prefix("worksheets/sheet")
        .and_then(|stem| stem.strip_suffix(".xml"))
        .is_some_and(|number| {
            !number.is_empty() && number.bytes().all(|byte| byte.is_ascii_digit())
        })
    {
        return Err(invalid(
            "The BEA worksheet location differs from the supported format.",
        ));
    }

    let strings = if zip
        .file_names()
        .any(|name| name.is_ok_and(|name| name == "xl/sharedStrings.xml"))
    {
        let xml = read_entry(&mut zip, "xl/sharedStrings.xml", 2 * 1024 * 1024)?;
        quick_xml::de::from_str::<Strings>(&xml)
            .map_err(format_error)?
            .entries
    } else {
        Vec::new()
    };
    let xml = read_entry(&mut zip, &format!("xl/{path}"), 8 * 1024 * 1024)?;
    let sheet: Sheet = quick_xml::de::from_str(&xml).map_err(format_error)?;
    let rows = rows(&sheet, &strings)?;
    estimates(&rows)
}

fn sheet_id(xml: &str) -> Result<String> {
    let mut reader = Reader::from_str(xml);
    loop {
        match reader.read_event().map_err(format_error)? {
            Event::Start(start) | Event::Empty(start)
                if start.local_name().as_ref() == b"sheet" =>
            {
                if start
                    .try_get_attribute("name")
                    .map_err(format_error)?
                    .is_some_and(|attribute| attribute.value == b"Vintage History".as_slice())
                    && let Some(attribute) =
                        start.try_get_attribute("r:id").map_err(format_error)?
                {
                    return String::from_utf8(attribute.value.into_owned()).map_err(format_error);
                }
            }
            Event::Eof => {
                return Err(invalid(
                    "Choose the BEA workbook with the Vintage History worksheet.",
                ));
            }
            _ => {}
        }
    }
}

fn read_entry(zip: &mut zip::ZipArchive<Cursor<&[u8]>>, name: &str, limit: u64) -> Result<String> {
    let entry = zip.by_name(name).map_err(format_error)?;
    if entry.size() > limit {
        return Err(invalid(
            "The BEA workbook expands beyond the supported size.",
        ));
    }
    let mut contents = String::new();
    entry
        .take(limit + 1)
        .read_to_string(&mut contents)
        .map_err(format_error)?;
    if contents.len() as u64 > limit {
        return Err(invalid(
            "The BEA workbook expands beyond the supported size.",
        ));
    }
    Ok(contents)
}

fn rows<'a>(sheet: &'a Sheet, strings: &'a [Label]) -> Result<Vec<[&'a str; 7]>> {
    let mut rows = Vec::new();
    let mut last = 0;
    for row in &sheet.data.rows {
        if row.number <= last {
            return Err(invalid(
                "BEA worksheet rows are duplicated or out of order.",
            ));
        }
        last = row.number;
        let mut values = [""; 7];
        let mut columns = [false; 7];
        for cell in &row.cells {
            let bytes = cell.address.as_bytes();
            let Some(column @ b'A'..=b'G') = bytes.first().copied() else {
                return Err(invalid("The BEA workbook has an unexpected column."));
            };
            let index = usize::from(column - b'A');
            if columns[index] || cell.address[1..].parse::<usize>().ok() != Some(row.number) {
                return Err(invalid(
                    "A BEA workbook cell repeats or names a different row.",
                ));
            }
            columns[index] = true;
            values[index] = match (cell.kind.as_str(), &cell.value, &cell.inline) {
                ("s", Some(value), _) => value
                    .parse::<usize>()
                    .ok()
                    .and_then(|index| strings.get(index))
                    .map(|label| label.text.trim())
                    .ok_or_else(|| invalid("A BEA workbook cell refers to missing text."))?,
                ("inlineStr", None, Some(label)) => label.text.trim(),
                ("n" | "str" | "", Some(value), None) => value.trim(),
                ("n" | "", None, None) => "",
                _ => {
                    return Err(invalid(
                        "The BEA workbook contains an unsupported cell value.",
                    ));
                }
            };
        }
        if values.iter().any(|value| !value.is_empty()) {
            rows.push(values);
        }
    }
    Ok(rows)
}

fn estimates(rows: &[[&str; 7]]) -> Result<(NaiveDate, Vec<Release>)> {
    let [title, updated, body @ ..] = rows else {
        return Err(invalid(
            "The BEA workbook does not contain a title and release date.",
        ));
    };
    if title[0] != TITLE {
        return Err(invalid(
            "Choose the quarterly GDP and GDI Vintage History workbook from BEA.",
        ));
    }
    let updated_on = updated[0]
        .strip_prefix("Last Updated ")
        .and_then(|value| NaiveDate::parse_from_str(value, "%B %e, %Y").ok())
        .ok_or_else(|| invalid("The BEA workbook update date is missing or invalid."))?;
    let start = body
        .iter()
        .position(|row| quarter_number(row[0]).is_ok())
        .ok_or_else(|| invalid("The BEA workbook contains no quarterly estimates."))?;
    let mut body = &body[start..];
    let mut last_quarter = None;
    let mut releases = Vec::new();
    while !body.is_empty() {
        let [quarter_row, percent, units, fields, remaining @ ..] = body else {
            return Err(invalid("The BEA workbook ends before a quarter's figures."));
        };
        let quarter = quarter_row[0];
        let number = quarter_number(quarter)?;
        if quarter_row[1..].iter().any(|value| !value.is_empty())
            || last_quarter.is_some_and(|previous| previous != number + 1)
            || [*percent, *units, *fields] != HEADERS
        {
            return Err(invalid(
                "The BEA quarter headings, column labels or units differ.",
            ));
        }
        last_quarter = Some(number);
        let count = remaining
            .iter()
            .position(|row| !row[0].is_empty())
            .unwrap_or(remaining.len());
        if count == 0 || releases.len() + count > MAX_RELEASES {
            return Err(invalid(
                "The BEA workbook has an unsupported number of releases.",
            ));
        }
        let mut last_date = None;
        for row in &remaining[..count] {
            let release = release(quarter, row)?;
            if last_date.is_some_and(|day| day <= release.released_on) {
                return Err(invalid(
                    "BEA release dates repeat or are out of order within a quarter.",
                ));
            }
            last_date = Some(release.released_on);
            releases.push(release);
        }
        body = &remaining[count..];
    }
    releases.reverse();
    Ok((updated_on, releases))
}

fn release(quarter: &str, row: &[&str; 7]) -> Result<Release> {
    let mut date_words = row[6].splitn(4, ' ');
    let date = date_words.by_ref().take(3).collect::<Vec<_>>().join(" ");
    let released_on = NaiveDate::parse_from_str(&date, "%b %e, %Y")
        .map_err(|_| invalid("A BEA release date is missing or invalid."))?;
    let note = match date_words.next().map_or("", str::trim) {
        "" => None,
        "GDP not open for revision" => Some(Note::OutputUnchanged),
        "GDI not published" => Some(Note::IncomeUnavailable),
        "Percent change in GDI not published" => Some(Note::IncomeGrowthUnavailable),
        "GDI percent change not published; GDP not revised" => {
            Some(Note::OutputUnchangedAndIncomeGrowthUnavailable)
        }
        _ => return Err(invalid("A BEA release carries an unrecognized note.")),
    };
    let missing = |value: &str| {
        if value == "....." {
            Ok(None)
        } else {
            amount(value).map(Some)
        }
    };
    Ok(Release {
        quarter: quarter.into(),
        released_on,
        stage: Stage::parse(row[1])?,
        gdp_usd_billions: amount(row[2])?,
        gdi_usd_billions: missing(row[3])?,
        real_gdp_growth_annualized_pct: amount(row[4])?,
        real_gdi_growth_annualized_pct: missing(row[5])?,
        note,
    })
}

fn amount(value: &str) -> Result<f64> {
    let (whole, fraction) = value.split_once('.').unwrap_or((value, ""));
    let error = || invalid("A BEA figure is missing or does not use the workbook's number format.");
    let mut groups = whole.trim_start_matches('-').split(',');
    let first = groups
        .next()
        .filter(|part| !part.is_empty())
        .ok_or_else(error)?;
    let digits = |part: &str| part.bytes().all(|byte| byte.is_ascii_digit());
    if !digits(first)
        || !digits(fraction)
        || (whole.contains(',')
            && (first.len() > 3 || !groups.all(|part| part.len() == 3 && digits(part))))
    {
        return Err(error());
    }
    value.replace(',', "").parse::<f64>().map_err(|_| error())
}

fn format_error(_: impl std::fmt::Display) -> crate::Error {
    invalid("The file is not in the supported BEA XLSX format.")
}
