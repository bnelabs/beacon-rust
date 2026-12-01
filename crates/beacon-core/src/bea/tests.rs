use super::*;
use crate::parse_cutoff;
use std::io::{Cursor, Write};
use zip::write::SimpleFileOptions;

fn fixture(revisions: &[&str], units: &str) -> Vec<u8> {
    let heading = [
        [
            "Vintage History of Quarterly Gross Domestic Product (GDP) and Gross Domestic Income (GDI) Estimates",
            "",
            "",
            "",
            "",
            "",
            "",
        ],
        ["Last Updated May 30, 2024", "", "", "", "", "", ""],
        ["2024Q1", "", "", "", "", "", ""],
        ["", "", "", "", "Percent Change", "", ""],
        ["", "Vintage", units, "", "from Preceding Period", "", ""],
        ["", "", "GDP", "GDI", "Real GDP", "Real GDI", "Release Date"],
    ];
    let mut sheet = String::from("<worksheet><sheetData>");
    use std::fmt::Write as _;
    for (index, row) in heading.into_iter().enumerate() {
        let number = index + 1;
        write!(sheet, "<row r=\"{number}\">").unwrap();
        for (column, value) in row
            .into_iter()
            .enumerate()
            .filter(|(_, value)| !value.is_empty())
        {
            let column = char::from(b'A' + column as u8);
            write!(
                sheet,
                "<c r=\"{column}{number}\" t=\"inlineStr\"><is><t>{value}</t></is></c>"
            )
            .unwrap();
        }
        sheet.push_str("</row>");
    }
    for (index, line) in revisions.iter().enumerate() {
        let number = index + heading.len() + 1;
        write!(sheet, "<row r=\"{number}\">").unwrap();
        for (column, value) in line.split('|').enumerate() {
            let column = char::from(b'B' + column as u8);
            write!(
                sheet,
                "<c r=\"{column}{number}\" t=\"inlineStr\"><is><t>{value}</t></is></c>"
            )
            .unwrap();
        }
        sheet.push_str("</row>");
    }
    sheet.push_str("</sheetData></worksheet>");
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for (path, xml) in [
        (
            "xl/workbook.xml",
            "<workbook xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\"><sheets><sheet name=\"Vintage History\" r:id=\"rId5\"/></sheets></workbook>",
        ),
        (
            "xl/_rels/workbook.xml.rels",
            "<Relationships><Relationship Id=\"rId5\" Target=\"worksheets/sheet5.xml\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet\"/></Relationships>",
        ),
        ("xl/worksheets/sheet5.xml", &sheet),
    ] {
        zip.start_file(path, SimpleFileOptions::default()).unwrap();
        zip.write_all(xml.as_bytes()).unwrap();
    }
    zip.finish().unwrap().into_inner()
}

const ADVANCE: &str = "Advance|28,284.5|.....|1.6|.....|Apr 25, 2024 GDI not published";
const SECOND: &str = "Second|28,255.9|27,635.1|1.3|1.5|May 30, 2024";
const UNITS: &str = "Billions of Current Dollars";

#[test]
fn revisions_use_public_and_local_clocks_independently() {
    let date = |value: &str| parse_cutoff(value).unwrap();
    let first = date("2024-05-30T16:00:00Z");
    let second = date("2024-05-31T16:00:00Z");
    let old = Workbook::parse(&fixture(&[ADVANCE], UNITS), first).unwrap();
    let latest = Workbook::parse(&fixture(&[SECOND, ADVANCE], UNITS), second).unwrap();
    let mut archive = Archive::default();
    assert_eq!(archive.accept(old, first).unwrap(), 1);
    let view = |archive: &Archive, at, clock| {
        let view = archive.as_of(at, clock, Some("2024Q1")).unwrap();
        serde_json::to_value(view).unwrap()
    };
    let just_before = date("2024-05-30T12:29:59Z");
    let before = view(&archive, just_before, Clock::Public);
    assert_eq!(archive.accept(latest.clone(), second).unwrap(), 1);
    assert_eq!(before, view(&archive, just_before, Clock::Public));
    assert_eq!(
        before["releases"][0]["release"]["real_gdp_growth_annualized_pct"],
        1.6
    );
    assert!(before["releases"][0]["release"]["gdi_usd_billions"].is_null());
    assert_eq!(
        view(&archive, date("2024-05-30T12:30:00Z"), Clock::Public)["releases"][0]["release"]["real_gdp_growth_annualized_pct"],
        1.3
    );
    assert_eq!(
        view(&archive, first, Clock::Local)["releases"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert_eq!(
        view(&archive, second, Clock::Local)["releases"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    let prior = archive.clone();
    assert_eq!(archive.accept(latest, date("2024-06-01")).unwrap(), 0);
    assert_eq!(archive, prior);

    let all_quarters = archive.as_of(second, Clock::Public, None).unwrap();
    assert_eq!(all_quarters.releases.len(), 1);
    let csv = all_quarters.csv().unwrap();
    let mut reader = csv::Reader::from_reader(csv.as_bytes());
    assert_eq!(reader.headers().unwrap().len(), 17);
    let line = reader.records().next().unwrap().unwrap();
    assert_eq!(line.get(5), Some("1.3"));
    assert_eq!(line.get(16), Some(all_quarters.input_sha256.as_str()));
}

#[test]
fn rejects_unit_changes_duplicate_dates_and_rewritten_estimates() {
    let read = parse_cutoff("2024-06-01").unwrap();
    assert!(Workbook::parse(&fixture(&[ADVANCE], "Millions of Current Dollars"), read).is_err());
    assert!(Workbook::parse(&fixture(&[ADVANCE, ADVANCE], UNITS), read).is_err());
    let mut archive = Archive::default();
    archive
        .accept(
            Workbook::parse(&fixture(&[ADVANCE], UNITS), read).unwrap(),
            read,
        )
        .unwrap();
    let before = archive.clone();
    let edited = ADVANCE.replace("1.6", "1.9");
    let changed = Workbook::parse(&fixture(&[SECOND, &edited], UNITS), read).unwrap();
    assert!(archive.accept(changed, read).is_err());
    assert_eq!(archive, before);
}

#[test]
fn date_only_release_uses_the_next_midnight_in_new_york() {
    let read = parse_cutoff("2024-06-01").unwrap();
    let edited = SECOND.replace("May 30", "May 29");
    let mut archive = Archive::default();
    archive
        .accept(
            Workbook::parse(&fixture(&[&edited], UNITS), read).unwrap(),
            read,
        )
        .unwrap();
    let before = parse_cutoff("2024-05-30T03:59:59Z").unwrap();
    let at = parse_cutoff("2024-05-30T04:00:00Z").unwrap();
    assert!(
        archive
            .as_of(before, Clock::Public, None)
            .unwrap()
            .releases
            .is_empty()
    );
    let view = archive.as_of(at, Clock::Public, None).unwrap();
    assert_eq!(view.releases[0].public_by, at);
    assert!(view.releases[0].announcement_url.is_none());
}
