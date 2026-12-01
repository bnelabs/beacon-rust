//! Weekly balances from dated H.8 releases, with source and receipt dates kept separately.

use chrono::{DateTime, Datelike, NaiveDate, TimeZone, Utc, Weekday};
use chrono_tz::America::New_York;
use scraper::{ElementRef, Html, Selector};
use serde::{Deserialize, Serialize};

use crate::{Result, digest, invalid, sha256, valid_sha256};

pub const ARCHIVE_URL: &str = "https://www.federalreserve.gov/releases/h8/";
pub const CALENDAR_URL: &str = "https://www.federalreserve.gov/releases/h8/releaseDates.json";
pub const MAX_HTML_BYTES: usize = 2 * 1024 * 1024;
pub const MAX_ARCHIVE_BYTES: usize = 1024 * 1024;
const MAX_RELEASES: usize = 1_040;
const TABLE_TITLE: &str = "Assets and Liabilities of Commercial Banks in the United States";
const UNITS: &str = "Seasonally adjusted, billions of dollars";

pub fn release_url(day: NaiveDate) -> String {
    format!("{ARCHIVE_URL}{}/", day.format("%Y%m%d"))
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Balances {
    pub week_ending: NaiveDate,
    pub cash_assets_usd_100m: u32,
    pub deposits_usd_100m: u32,
    pub borrowings_usd_100m: u32,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Release {
    pub listed_on: NaiveDate,
    pub cover_date: NaiveDate,
    pub retrieved_at: DateTime<Utc>,
    pub source_sha256: String,
    pub previous: Balances,
    pub latest: Balances,
}

impl Release {
    pub fn from_html(
        bytes: &[u8],
        listed_on: NaiveDate,
        retrieved_at: DateTime<Utc>,
    ) -> Result<Self> {
        if bytes.is_empty() || bytes.len() > MAX_HTML_BYTES {
            return Err(invalid("Choose an H.8 release HTML file of at most 2 MiB."));
        }
        let html = std::str::from_utf8(bytes)
            .map_err(|_| invalid("The H.8 release is not UTF-8 HTML."))?;
        let document = Html::parse_document(html);
        let root = document.root_element();
        let date_selector = selector(".dates");
        let mut dates = root.select(&date_selector);
        let cover_date = dates
            .next()
            .filter(|_| dates.next().is_none())
            .and_then(|element| {
                let text = words(element);
                let date = text.strip_prefix("Release Date:")?.trim();
                NaiveDate::parse_from_str(date, "%B %e, %Y").ok()
            })
            .ok_or_else(|| invalid("The H.8 cover date is missing or ambiguous."))?;
        let table_selector = selector("table");
        let units_selector = selector(".tableunit");
        let mut chosen = Vec::new();
        for table in root.select(&table_selector) {
            let title = table.value().attr("title").unwrap_or_default();
            if title.strip_prefix("Table 2. ").unwrap_or(title) != TABLE_TITLE {
                continue;
            }
            let units = previous_element(table).or_else(|| {
                let container = table.parent().and_then(ElementRef::wrap)?;
                previous_element(container)
            });
            let Some(units) = units.filter(|element| units_selector.matches(element)) else {
                continue;
            };
            let label = words(units);
            if label.trim_end_matches('.').trim_end_matches(" (continued)") == UNITS {
                chosen.push(table);
            }
        }
        if !(1..=2).contains(&chosen.len()) {
            return Err(invalid(
                "The seasonally adjusted H.8 table for all US commercial banks is missing or ambiguous.",
            ));
        }
        let mut weeks = None;
        let mut amounts = [None; 3];
        for table in chosen {
            let (columns, days) = weekly_columns(table, cover_date)?;
            if weeks.replace(days).is_some_and(|previous| previous != days) {
                return Err(invalid(
                    "The H.8 table and its continuation disagree on the weeks.",
                ));
            }
            read_balances(table, columns, &mut amounts)?;
        }
        let [Some(cash), Some(deposits), Some(borrowings)] = amounts else {
            return Err(invalid(
                "H.8 cash assets, deposits or borrowings are missing.",
            ));
        };
        let weeks = weeks.expect("at least one verified table");
        let balance = |index: usize| Balances {
            week_ending: weeks[index],
            cash_assets_usd_100m: cash[index],
            deposits_usd_100m: deposits[index],
            borrowings_usd_100m: borrowings[index],
        };
        let release = Self {
            listed_on,
            cover_date,
            retrieved_at,
            source_sha256: sha256(bytes),
            previous: balance(0),
            latest: balance(1),
        };
        release.validate()?;
        Ok(release)
    }

    fn validate(&self) -> Result<()> {
        let valid_balance = |balance: &Balances| {
            balance.week_ending.weekday() == Weekday::Wed
                && [
                    balance.cash_assets_usd_100m,
                    balance.deposits_usd_100m,
                    balance.borrowings_usd_100m,
                ]
                .iter()
                .all(|value| (1..=10_000_000).contains(value))
        };
        if !(2018..=9999).contains(&self.listed_on.year())
            || (self.cover_date - self.listed_on).num_days().abs() > 7
            || self.retrieved_at.with_timezone(&New_York).date_naive() < self.availability_date()
            || !(1..=21).contains(&(self.cover_date - self.latest.week_ending).num_days())
            || (self.latest.week_ending - self.previous.week_ending).num_days() != 7
            || !valid_sha256(&self.source_sha256)
            || !valid_balance(&self.previous)
            || !valid_balance(&self.latest)
        {
            return Err(invalid(
                "The H.8 dates, units, balances or source checksum are invalid.",
            ));
        }
        Ok(())
    }

    pub(super) fn availability_date(&self) -> NaiveDate {
        self.cover_date.max(self.listed_on)
    }

    /// A date-only copy enters after both its cover and listing days in New York.
    pub fn public_by(&self) -> DateTime<Utc> {
        New_York
            .from_local_datetime(
                &self
                    .availability_date()
                    .succ_opt()
                    .expect("validated H.8 date")
                    .and_time(chrono::NaiveTime::MIN),
            )
            .single()
            .expect("midnight in New York")
            .to_utc()
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Archive {
    schema_version: u32,
    pub input_sha256: String,
    pub releases: Vec<Release>,
}

impl Archive {
    pub fn new(mut releases: Vec<Release>) -> Result<Self> {
        releases.sort_unstable_by_key(|release| release.listed_on);
        let archive = Self {
            schema_version: 1,
            input_sha256: digest(&releases)?,
            releases,
        };
        archive.validate()?;
        Ok(archive)
    }

    pub fn read(bytes: &[u8]) -> Result<Self> {
        if bytes.len() > MAX_ARCHIVE_BYTES {
            return Err(invalid("Choose an H.8 archive JSON file of at most 1 MiB."));
        }
        let archive: Self = serde_json::from_slice(bytes)?;
        archive.validate()?;
        Ok(archive)
    }

    pub(super) fn validate(&self) -> Result<()> {
        if self.schema_version != 1
            || self.releases.len() > MAX_RELEASES
            || self
                .releases
                .windows(2)
                .any(|pair| pair[0].listed_on >= pair[1].listed_on)
            || self.input_sha256 != digest(&self.releases)?
        {
            return Err(invalid(
                "The H.8 archive version, dates or checksum differ.",
            ));
        }
        for release in &self.releases {
            release.validate()?;
        }
        Ok(())
    }
}

fn selector(value: &str) -> Selector {
    Selector::parse(value).expect("static H.8 HTML selector")
}

fn words(element: ElementRef<'_>) -> String {
    element
        .text()
        .flat_map(str::split_whitespace)
        .collect::<Vec<_>>()
        .join(" ")
}

fn previous_element(element: ElementRef<'_>) -> Option<ElementRef<'_>> {
    let mut sibling = element.prev_sibling();
    while let Some(node) = sibling {
        if let Some(element) = ElementRef::wrap(node) {
            return Some(element);
        }
        sibling = node.prev_sibling();
    }
    None
}

fn weekly_columns<'a>(
    table: ElementRef<'a>,
    cover_date: NaiveDate,
) -> Result<([&'a str; 2], [NaiveDate; 2])> {
    let selector = selector("thead tr:nth-child(2) th");
    let columns: Vec<_> = table.select(&selector).collect();
    let [.., previous, latest] = columns.as_slice() else {
        return Err(invalid("Two H.8 weekly columns are required."));
    };
    let read = |column: ElementRef<'a>| {
        let short_date = words(column);
        let parse =
            |year| NaiveDate::parse_from_str(&format!("{year} {short_date}"), "%Y %b %e").ok();
        let date = parse(cover_date.year())
            .filter(|date| *date < cover_date)
            .or_else(|| parse(cover_date.year() - 1))?;
        Some((column.value().attr("id")?, date))
    };
    let (latest_id, latest) =
        read(*latest).ok_or_else(|| invalid("The latest H.8 weekly column is missing."))?;
    let (previous_id, previous) =
        read(*previous).ok_or_else(|| invalid("The preceding H.8 weekly column is missing."))?;
    if latest_id.is_empty() || previous_id.is_empty() || latest_id == previous_id {
        return Err(invalid("The H.8 weekly column IDs are ambiguous."));
    }
    Ok(([previous_id, latest_id], [previous, latest]))
}

fn read_balances(
    table: ElementRef<'_>,
    columns: [&str; 2],
    amounts: &mut [Option<[u32; 2]>; 3],
) -> Result<()> {
    let label_selector = selector("th:nth-child(2)");
    let cell_selector = selector("td[headers]");
    for row in table.select(&selector("tbody tr")) {
        let label = row
            .select(&label_selector)
            .next()
            .and_then(|label| label.text().next())
            .unwrap_or_default();
        let index = match label.trim() {
            "Cash assets" => 0,
            "Deposits" => 1,
            "Borrowings" => 2,
            _ => continue,
        };
        let read_amount = |column_id| {
            let mut cells = row.select(&cell_selector).filter(|cell| {
                cell.value()
                    .attr("headers")
                    .unwrap_or_default()
                    .split_whitespace()
                    .any(|id| id == column_id)
            });
            cells
                .next()
                .filter(|_| cells.next().is_none())
                .and_then(|cell| amount_in_tenths(&words(cell)))
                .ok_or_else(|| {
                    invalid(format!(
                        "The H.8 {} amount is missing or ambiguous.",
                        label.trim()
                    ))
                })
        };
        let pair = [read_amount(columns[0])?, read_amount(columns[1])?];
        if amounts[index].replace(pair).is_some() {
            return Err(invalid(format!("The H.8 table repeats {}.", label.trim())));
        }
    }
    Ok(())
}

fn amount_in_tenths(text: &str) -> Option<u32> {
    let (integer, decimal) = text.split_once('.')?;
    let mut groups = integer.split(',');
    let first = groups.next()?;
    if first.is_empty()
        || !first.bytes().all(|byte| byte.is_ascii_digit())
        || decimal.len() != 1
        || !decimal.bytes().all(|byte| byte.is_ascii_digit())
    {
        return None;
    }
    let mut amount: u32 = first.parse().ok()?;
    for (index, group) in groups.enumerate() {
        if (index == 0 && first.len() > 3)
            || group.len() != 3
            || !group.bytes().all(|byte| byte.is_ascii_digit())
        {
            return None;
        }
        amount = amount
            .checked_mul(1_000)?
            .checked_add(group.parse().ok()?)?;
    }
    amount.checked_mul(10)?.checked_add(decimal.parse().ok()?)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> String {
        format!(
            r#"<div class="dates">Release Date: January 8, 2021</div>
            <div><span class="tableunit">{UNITS}.</span><table title="Table 2. {TABLE_TITLE}">
            <thead><tr><th colspan="2">Account</th><th>Week ending</th></tr>
            <tr><th id="first">Dec 23</th><th id="second">Dec 30</th></tr></thead><tbody>
            <tr><th>29</th><th>Cash assets <a>21</a></th><td headers="second">2,345.6</td><td headers="first">2,300.4</td></tr>
            <tr><th>34</th><th>Deposits</th><td headers="first">10,202.7</td><td headers="second">10,030.4</td></tr>
            <tr><th>37</th><th>Borrowings</th><td headers="first">128.7</td><td headers="second">99.0</td></tr>
            </tbody></table></div>"#
        )
    }

    #[test]
    fn dates_and_cells_follow_headers_and_new_york_midnight() {
        let listed = NaiveDate::from_ymd_opt(2021, 1, 8).unwrap();
        let receipt = listed.and_hms_opt(22, 30, 0).unwrap().and_utc();
        let release = Release::from_html(sample().as_bytes(), listed, receipt).unwrap();
        assert_eq!(release.latest.week_ending.to_string(), "2020-12-30");
        assert_eq!(release.latest.cash_assets_usd_100m, 23_456);
        assert_eq!(release.previous.deposits_usd_100m, 102_027);
        assert_eq!(release.latest.borrowings_usd_100m, 990);
        assert_eq!(
            release.public_by().to_rfc3339(),
            "2021-01-09T05:00:00+00:00"
        );
        let archive = Archive::new(vec![release.clone()]).unwrap();
        let mut changed = archive.clone();
        changed.releases[0].latest.cash_assets_usd_100m += 1;
        assert!(Archive::read(&serde_json::to_vec(&changed).unwrap()).is_err());
        assert!(Archive::new(vec![release.clone(), release]).is_err());
    }

    #[test]
    fn rejects_incompatible_units_and_ambiguous_columns() {
        let listed = NaiveDate::from_ymd_opt(2021, 1, 8).unwrap();
        let receipt = listed.and_hms_opt(22, 30, 0).unwrap().and_utc();
        for bad in [
            sample().replace("Seasonally", "Not seasonally"),
            sample().replace("billions", "millions"),
            sample().replace("headers=\"second\"", "headers=\"first\""),
        ] {
            assert!(Release::from_html(bad.as_bytes(), listed, receipt).is_err());
        }
        assert_eq!(amount_in_tenths("1,03.2"), None);
        assert_eq!(amount_in_tenths("1,003.2"), Some(10_032));
    }

    #[test]
    fn a_later_archive_listing_controls_availability() {
        let listed = NaiveDate::from_ymd_opt(2021, 1, 11).unwrap();
        let receipt = listed.and_hms_opt(22, 30, 0).unwrap().and_utc();
        let release = Release::from_html(sample().as_bytes(), listed, receipt).unwrap();
        assert_eq!(release.cover_date.to_string(), "2021-01-08");
        assert_eq!(
            release.public_by().to_rfc3339(),
            "2021-01-12T05:00:00+00:00"
        );
    }
}
