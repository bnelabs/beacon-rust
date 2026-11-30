//! Publication-aware archive of the Fed's Wednesday primary credit balance.

use chrono::{DateTime, Datelike, Days, NaiveDate, NaiveTime, TimeZone, Utc, Weekday};
use chrono_tz::America::New_York;
use scraper::{ElementRef, Html, Selector};
use serde::{Deserialize, Serialize};

use crate::{Result, digest, invalid, sha256, valid_sha256};

pub const SERIES: &str = "WLCFLPCL";
pub const MAX_HTML_BYTES: usize = 2 * 1024 * 1024;
pub const MAX_ARCHIVE_BYTES: usize = 1024 * 1024;
pub const ARCHIVE_URL: &str = "https://www.federalreserve.gov/releases/h41/";
pub const CALENDAR_URL: &str = "https://www.federalreserve.gov/releases/h41/releaseDates.json";
pub const MAX_CALENDAR_BYTES: usize = 512 * 1024;
const MAX_RELEASES: usize = 1_040;
const TABLE_ONE: &str = "1. Factors Affecting Reserve Balances of Depository Institutions";
const UNITS: &str = "Millions of dollars";

pub fn release_url(day: NaiveDate) -> String {
    format!("{ARCHIVE_URL}{}/", day.format("%Y%m%d"))
}

#[derive(Debug, Serialize)]
pub struct Calendar {
    pub from: NaiveDate,
    pub through: NaiveDate,
    pub retrieved_at: DateTime<Utc>,
    pub source_sha256: String,
    pub release_dates: Vec<NaiveDate>,
}

#[derive(Deserialize)]
struct CalendarYear {
    #[serde(rename = "yearValue")]
    year: String,
    #[serde(rename = "Months")]
    months: Vec<CalendarMonth>,
}

#[derive(Deserialize)]
struct CalendarMonth {
    #[serde(rename = "MonthValue")]
    month: String,
    #[serde(rename = "Dates")]
    dates: Vec<String>,
}

impl Calendar {
    pub fn from_json(
        bytes: &[u8],
        from: NaiveDate,
        through: NaiveDate,
        retrieved_at: DateTime<Utc>,
    ) -> Result<Self> {
        if bytes.is_empty() || bytes.len() > MAX_CALENDAR_BYTES {
            return Err(invalid(
                "The Federal Reserve calendar must be at most 512 KiB.",
            ));
        }
        if from.year() < 2003
            || through < from
            || through.year() - from.year() > 11
            || through > retrieved_at.with_timezone(&New_York).date_naive()
        {
            return Err(invalid(
                "Choose published dates in up to 12 calendar years, from 2003 onward.",
            ));
        }
        let periods: Vec<CalendarYear> = serde_json::from_slice(bytes)?;
        let mut release_dates = std::collections::BTreeSet::new();
        for year in periods {
            for month in year.months {
                for value in month.dates {
                    let day = NaiveDate::parse_from_str(&value, "%Y%m%d").map_err(|_| {
                        invalid("The Federal Reserve calendar contains an invalid date.")
                    })?;
                    if day < from || day > through {
                        continue;
                    }
                    if value.len() != 8
                        || day.format("%Y").to_string() != year.year
                        || day.format("%Y%m").to_string() != month.month
                        || !release_dates.insert(day)
                    {
                        return Err(invalid(
                            "The Federal Reserve calendar repeats or mislabels a release date.",
                        ));
                    }
                }
            }
        }
        if release_dates.is_empty() {
            return Err(invalid(
                "The calendar has no Federal Reserve releases in this date range.",
            ));
        }
        Ok(Self {
            from,
            through,
            retrieved_at,
            source_sha256: sha256(bytes),
            release_dates: release_dates.into_iter().collect(),
        })
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Release {
    pub observed_on: NaiveDate,
    pub released_on: NaiveDate,
    pub published_at: Option<DateTime<Utc>>,
    pub retrieved_at: DateTime<Utc>,
    pub usd_millions: i64,
    pub source_sha256: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub calendar_date: Option<NaiveDate>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub clock_note: Option<ClockNote>,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ClockNote {
    InconsistentTimeZone,
    RevisedCoverDate,
}

impl Release {
    pub fn from_html(
        bytes: &[u8],
        expected_release: Option<NaiveDate>,
        retrieved_at: DateTime<Utc>,
    ) -> Result<Self> {
        let release = Self::read_html(bytes, None, retrieved_at)?;
        if expected_release.is_some_and(|date| date != release.released_on) {
            return Err(invalid("The Fed returned a different release date."));
        }
        Ok(release)
    }

    pub fn from_calendar_html(
        bytes: &[u8],
        listed_on: NaiveDate,
        retrieved_at: DateTime<Utc>,
    ) -> Result<Self> {
        Self::read_html(bytes, Some(listed_on), retrieved_at)
    }

    fn read_html(
        bytes: &[u8],
        listed_on: Option<NaiveDate>,
        retrieved_at: DateTime<Utc>,
    ) -> Result<Self> {
        if bytes.is_empty() || bytes.len() > MAX_HTML_BYTES {
            return Err(invalid("Choose a Fed release HTML file of at most 2 MiB."));
        }
        let html = std::str::from_utf8(bytes)
            .map_err(|_| invalid("The Fed release must be saved as UTF-8 HTML."))?;
        let document = Html::parse_document(html);
        let root = document.root_element();
        let text = words(root);
        let released_on = text
            .split_once("Release Date:")
            .and_then(|(_, rest)| leading_date(rest))
            .ok_or_else(|| invalid("The Fed release date was missing."))?;
        let calendar_date = listed_on.filter(|day| *day != released_on);
        let (notice, table_text) = text
            .split_once(TABLE_ONE)
            .ok_or_else(|| invalid("The Fed release did not contain Table 1."))?;
        if !table_text.trim_start().starts_with(UNITS) {
            return Err(invalid(
                "Table 1 must report balances in millions of US dollars.",
            ));
        }
        let (published_at, clock_note) = publication_time(notice, released_on, calendar_date)?;
        let selector = Selector::parse("#t1h1c3").expect("static Wednesday column selector");
        let mut headers = root.select(&selector);
        let (observed_on, usd_millions) = match headers.next() {
            Some(header) if headers.next().is_none() => table_row(header)?,
            Some(_) => return Err(invalid("Table 1 has duplicate Wednesday columns.")),
            None => preformatted_row(root)?,
        };
        let release = Self {
            observed_on,
            released_on,
            published_at,
            retrieved_at,
            usd_millions,
            source_sha256: sha256(bytes),
            calendar_date,
            clock_note,
        };
        release.validate()?;
        Ok(release)
    }

    fn validate(&self) -> Result<()> {
        if !(2003..=9999).contains(&self.released_on.year())
            || self.observed_on.weekday() != Weekday::Wed
            || !(1..=7).contains(&(self.released_on - self.observed_on).num_days())
            || self.retrieved_at.with_timezone(&New_York).date_naive() < self.released_on
            || self.published_at.is_some_and(|instant| {
                instant > self.retrieved_at
                    || instant.with_timezone(&New_York).date_naive() != self.released_on
            })
            || self.calendar_date.is_some_and(|day| {
                self.released_on - day != chrono::TimeDelta::days(1) || day <= self.observed_on
            })
            || (self.published_at.is_some() && self.clock_note.is_some())
            || self.usd_millions < 0
            || !valid_sha256(&self.source_sha256)
        {
            return Err(invalid(
                "The Fed balance, dates or source checksum are invalid.",
            ));
        }
        Ok(())
    }

    /// Date-only releases enter a historical study after the entire Eastern day.
    pub fn public_by(&self) -> DateTime<Utc> {
        self.published_at.unwrap_or_else(|| {
            New_York
                .from_local_datetime(
                    &self
                        .released_on
                        .succ_opt()
                        .expect("validated release date")
                        .and_time(NaiveTime::MIN),
                )
                .single()
                .expect("midnight in New York")
                .to_utc()
        })
    }

    pub fn source_url(&self) -> String {
        release_url(self.calendar_date.unwrap_or(self.released_on))
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Clock {
    Public,
    Local,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Archive {
    schema_version: u32,
    pub series: String,
    pub input_sha256: String,
    pub releases: Vec<Release>,
}

#[derive(Serialize)]
pub struct View<'a> {
    pub series: &'a str,
    pub input_sha256: &'a str,
    pub cutoff: DateTime<Utc>,
    pub clock: Clock,
    pub releases: Vec<KnownRelease<'a>>,
    pub weekly_change_usd_millions: Option<i64>,
}

#[derive(Serialize)]
pub struct KnownRelease<'a> {
    #[serde(flatten)]
    pub release: &'a Release,
    pub public_by: DateTime<Utc>,
    pub source_url: String,
}

impl Archive {
    pub fn new() -> Self {
        Self {
            schema_version: 1,
            series: SERIES.into(),
            input_sha256: digest(&Vec::<Release>::new()).expect("empty archive serializes"),
            releases: Vec::new(),
        }
    }

    pub fn insert(&mut self, release: Release) -> Result<()> {
        release.validate()?;
        match self
            .releases
            .binary_search_by_key(&release.observed_on, |stored| stored.observed_on)
        {
            Ok(index) => {
                let existing = &self.releases[index];
                if (
                    existing.released_on,
                    existing.published_at,
                    existing.usd_millions,
                ) != (
                    release.released_on,
                    release.published_at,
                    release.usd_millions,
                ) {
                    return Err(invalid(
                        "This Fed week conflicts with the saved copy. Keep the releases in separate archives.",
                    ));
                }
                // A later receipt must never replace the time first recorded.
                if release.retrieved_at < existing.retrieved_at {
                    self.releases[index] = release;
                }
            }
            Err(index) if self.releases.len() < MAX_RELEASES => {
                self.releases.insert(index, release)
            }
            Err(_) => {
                return Err(invalid(
                    "A Fed archive can hold at most 1,040 weekly releases.",
                ));
            }
        }
        self.input_sha256 = digest(&self.releases)?;
        Ok(())
    }

    pub fn read(bytes: &[u8]) -> Result<Self> {
        if bytes.len() > MAX_ARCHIVE_BYTES {
            return Err(invalid("Choose a Fed archive JSON file of at most 1 MiB."));
        }
        let archive: Self = serde_json::from_slice(bytes)?;
        archive.validate()?;
        Ok(archive)
    }

    pub fn merge(&mut self, other: Self) -> Result<()> {
        self.validate()?;
        other.validate()?;
        let mut staged = self.clone();
        for release in other.releases {
            staged.insert(release)?;
        }
        *self = staged;
        Ok(())
    }

    pub(crate) fn validate(&self) -> Result<()> {
        if self.schema_version != 1
            || self.series != SERIES
            || self.releases.len() > MAX_RELEASES
            || self
                .releases
                .windows(2)
                .any(|pair| pair[0].observed_on >= pair[1].observed_on)
            || self.input_sha256 != digest(&self.releases)?
        {
            return Err(invalid(
                "The Fed archive version, ordering or input checksum differs.",
            ));
        }
        for release in &self.releases {
            release.validate()?;
        }
        Ok(())
    }

    pub fn as_of(&self, cutoff: DateTime<Utc>, clock: Clock) -> Result<View<'_>> {
        self.validate()?;
        let releases: Vec<_> = self
            .releases
            .iter()
            .rev()
            .filter_map(|release| {
                let public_by = release.public_by();
                let visible_at = match clock {
                    Clock::Public => public_by,
                    Clock::Local => release.retrieved_at,
                };
                (visible_at <= cutoff).then(|| KnownRelease {
                    release,
                    public_by,
                    source_url: release.source_url(),
                })
            })
            .collect();
        let weekly_change_usd_millions = releases
            .first()
            .zip(releases.get(1))
            .filter(|(latest, previous)| {
                previous.release.observed_on.checked_add_days(Days::new(7))
                    == Some(latest.release.observed_on)
            })
            .map(|(latest, previous)| latest.release.usd_millions - previous.release.usd_millions);
        Ok(View {
            series: &self.series,
            input_sha256: &self.input_sha256,
            cutoff,
            clock,
            releases,
            weekly_change_usd_millions,
        })
    }
}

impl Default for Archive {
    fn default() -> Self {
        Self::new()
    }
}

fn words(element: ElementRef<'_>) -> String {
    element
        .text()
        .flat_map(str::split_whitespace)
        .collect::<Vec<_>>()
        .join(" ")
}

fn leading_date(text: &str) -> Option<NaiveDate> {
    let mut tokens = text.split_whitespace();
    let first = tokens.next()?;
    let (month, weekday) = match first
        .strip_suffix(',')
        .and_then(|word| word.parse::<Weekday>().ok())
    {
        Some(weekday) => (tokens.next()?, Some(weekday)),
        None => (first, None),
    };
    let date = date_fields(month, tokens.next()?, tokens.next()?)?;
    if weekday.is_some_and(|weekday| date.weekday() != weekday) {
        return None;
    }
    Some(date)
}

fn date_fields(month: &str, day: &str, year: &str) -> Option<NaiveDate> {
    let date = format!("{month} {day} {year}");
    NaiveDate::parse_from_str(&date, "%B %e, %Y")
        .or_else(|_| NaiveDate::parse_from_str(&date, "%b %e, %Y"))
        .ok()
}

fn publication_time(
    notice: &str,
    released_on: NaiveDate,
    calendar_date: Option<NaiveDate>,
) -> Result<(Option<DateTime<Utc>>, Option<ClockNote>)> {
    let Some((_, details)) = notice.split_once("For Release at") else {
        return Ok((None, None));
    };
    let invalid_time = || invalid("The Fed's printed release time could not be verified.");
    let mut parts = details.trim_start().splitn(4, ' ');
    let hours = parts.next().ok_or_else(invalid_time)?;
    let meridiem = parts.next().ok_or_else(invalid_time)?.replace('.', "");
    let time = NaiveTime::parse_from_str(&format!("{hours} {meridiem}"), "%I:%M %p")
        .map_err(|_| invalid_time())?;
    let zone = parts.next().ok_or_else(invalid_time)?;
    let rest = parts.next().ok_or_else(invalid_time)?;
    let rest = match zone {
        "Eastern" => rest
            .split_once(' ')
            .filter(|(word, _)| word.eq_ignore_ascii_case("time"))
            .map(|(_, date)| date)
            .ok_or_else(invalid_time)?,
        "EDT" | "EST" => rest,
        _ => return Err(invalid_time()),
    };
    let date = leading_date(rest).ok_or_else(invalid_time)?;
    if date != released_on {
        if released_on - date == chrono::TimeDelta::days(1)
            && (calendar_date == Some(date) || notice.contains("cover note was revised"))
        {
            return Ok((None, Some(ClockNote::RevisedCoverDate)));
        }
        return Err(invalid_time());
    }
    let local = New_York
        .from_local_datetime(&released_on.and_time(time))
        .single()
        .ok_or_else(invalid_time)?;
    if zone != "Eastern" && local.format("%Z").to_string() != zone {
        return Ok((None, Some(ClockNote::InconsistentTimeZone)));
    }
    Ok((Some(local.to_utc()), None))
}

fn table_row(header: ElementRef<'_>) -> Result<(NaiveDate, i64)> {
    let missing = || invalid("Table 1 needs one Primary credit balance in the Wednesday column.");
    let label = words(header);
    let date =
        leading_date(label.strip_prefix("Wednesday ").ok_or_else(missing)?).ok_or_else(missing)?;
    let table = header
        .ancestors()
        .filter_map(ElementRef::wrap)
        .find(|node| node.value().name() == "table")
        .ok_or_else(missing)?;
    let row_selector = Selector::parse("tr").expect("static row selector");
    let rows: Vec<_> = table
        .select(&row_selector)
        .map(|row| row.child_elements().collect::<Vec<_>>())
        .filter(|cells| {
            cells
                .first()
                .is_some_and(|cell| words(*cell) == "Primary credit")
        })
        .collect();
    let [cells] = rows.as_slice() else {
        return Err(missing());
    };
    let [_, _, _, _, value] = cells.as_slice() else {
        return Err(missing());
    };
    Ok((date, amount(&words(*value))?))
}

fn preformatted_row(root: ElementRef<'_>) -> Result<(NaiveDate, i64)> {
    let missing =
        || invalid("The older Fed release needs one Table 1 Wednesday primary credit balance.");
    let selector = Selector::parse("pre").expect("static preformatted selector");
    let table = root
        .select(&selector)
        .map(|element| element.text().collect::<String>())
        .find(|text| text.contains(TABLE_ONE))
        .ok_or_else(missing)?;
    let (_, data) = table.split_once(TABLE_ONE).ok_or_else(missing)?;
    let mut lines = data.lines().map(str::trim).filter(|line| !line.is_empty());
    if lines.next() != Some(UNITS) || !lines.next().is_some_and(|line| line.ends_with("Wednesday"))
    {
        return Err(missing());
    }
    let column = lines.next().ok_or_else(missing)?;
    let mut fields = column.split_whitespace().rev();
    let year = fields.next().ok_or_else(missing)?;
    let day = fields.next().ok_or_else(missing)?;
    let month = fields.next().ok_or_else(missing)?;
    let date = date_fields(month, day, year).ok_or_else(missing)?;
    let mut values = lines
        .take_while(|line| !line.starts_with("2. "))
        .filter(|line| line.starts_with("Primary credit "))
        .map(|line| line.split_whitespace().last().expect("nonempty line"));
    let value = values.next().ok_or_else(missing)?;
    if values.next().is_some() {
        return Err(missing());
    }
    Ok((date, amount(value)?))
}

fn amount(text: &str) -> Result<i64> {
    let mut groups = text.split(',');
    let first = groups.next().unwrap_or_default();
    if first.is_empty()
        || !first.bytes().all(|byte| byte.is_ascii_digit())
        || (text.contains(',') && first.len() > 3)
        || groups.any(|group| group.len() != 3 || !group.bytes().all(|byte| byte.is_ascii_digit()))
    {
        return Err(invalid(
            "Primary credit must be a whole number of millions of US dollars.",
        ));
    }
    text.replace(',', "")
        .parse()
        .map_err(|_| invalid("The Primary credit balance is too large."))
}

#[cfg(test)]
mod tests {
    use crate::parse_cutoff;

    use super::*;

    // The Wednesday levels and release clock are from the Fed pages on these dates.
    const MARCH_2020: &str = "<p>Release Date: March 19, 2020</p>
        <pre>For Release at
        4:30 P.M. EDT
        March 19, 2020
        1. Factors Affecting Reserve Balances of Depository Institutions
        Millions of dollars
        Reserve Bank credit, related items, and    Averages of daily figures    Wednesday
        reserve balances of depository institutions at    Week ended    Change from week ended    Mar 18, 2020
        Federal Reserve Banks    Mar 18, 2020    Mar 11, 2020    Mar 20, 2019
        Primary credit     6,687    + 6,679    + 6,686    28,224
        2. Maturity Distribution
        Primary credit     28,224
        </pre>";

    const MARCH_2023: &str = "<p>Release Date: Thursday, March 16, 2023</p>
        <div>For Release at<br>4:30 P.M. Eastern time<br>March 16, 2023</div>
        <p>1. Factors Affecting Reserve Balances of Depository Institutions</p>
        <p>Millions of dollars</p>
        <table><thead><tr><td id='t1h1c3'>Wednesday<br>Mar 15, 2023</td></tr></thead>
        <tbody><tr><td>Primary credit</td><td>84,957</td><td>+</td><td>+</td><td>&nbsp;152,853</td></tr>
        <tr><td>Bank Term Funding Program</td><td>2</td><td>+</td><td>+</td><td>11</td></tr></tbody></table>";

    fn date(s: &str) -> NaiveDate {
        s.parse().unwrap()
    }

    #[test]
    fn extracts_the_level_and_applies_distinct_clocks_to_real_release_dates() {
        let receipt = parse_cutoff("2026-11-28T17:40:00Z").unwrap();
        let old =
            Release::from_html(MARCH_2020.as_bytes(), Some(date("2020-03-19")), receipt).unwrap();
        assert_eq!(old.usd_millions, 28_224);
        assert_eq!(
            old.public_by(),
            parse_cutoff("2020-03-19T20:30:00Z").unwrap()
        );
        let high =
            Release::from_html(MARCH_2023.as_bytes(), Some(date("2023-03-16")), receipt).unwrap();
        assert_eq!(high.usd_millions, 152_853);
        assert_eq!(high.observed_on, date("2023-03-15"));
        let date_only = MARCH_2023
            .replace("Thursday, March 16", "Thursday, March 9")
            .replace(
                "<div>For Release at<br>4:30 P.M. Eastern time<br>March 16, 2023</div>",
                "",
            )
            .replace("Mar 15, 2023", "Mar 8, 2023")
            .replace("152,853", "4,581");
        let low =
            Release::from_html(date_only.as_bytes(), Some(date("2023-03-09")), receipt).unwrap();
        assert_eq!(low.published_at, None);
        assert_eq!(
            low.public_by(),
            parse_cutoff("2023-03-10T05:00:00Z").unwrap()
        );
        let mut archive = Archive::new();
        archive.insert(high.clone()).unwrap();
        archive.insert(low).unwrap();
        let checksum = archive.input_sha256.clone();
        archive
            .insert(Release {
                retrieved_at: receipt + Days::new(1),
                ..high.clone()
            })
            .unwrap();
        assert_eq!(archive.input_sha256, checksum);
        assert!(
            archive
                .insert(Release {
                    usd_millions: 3,
                    ..high
                })
                .is_err()
        );
        let archive = Archive::read(&serde_json::to_vec(&archive).unwrap()).unwrap();
        let before = parse_cutoff("2023-03-16T20:29:59Z").unwrap();
        assert_eq!(
            archive.as_of(before, Clock::Public).unwrap().releases[0]
                .release
                .usd_millions,
            4_581
        );
        assert!(
            archive
                .as_of(before, Clock::Local)
                .unwrap()
                .releases
                .is_empty()
        );
        let at_release = parse_cutoff("2023-03-16T20:30:00Z").unwrap();
        assert_eq!(
            archive
                .as_of(at_release, Clock::Public)
                .unwrap()
                .weekly_change_usd_millions,
            Some(148_272)
        );
        assert_eq!(
            archive.as_of(receipt, Clock::Local).unwrap().releases.len(),
            2
        );
    }

    #[test]
    fn rejects_wrong_date_wrong_units_and_tampering() {
        let receipt = parse_cutoff("2026-11-28").unwrap();
        assert!(
            Release::from_html(MARCH_2023.as_bytes(), Some(date("2023-03-15")), receipt).is_err()
        );
        let changed = MARCH_2023.replace("Millions of dollars", "Billions of dollars");
        assert!(Release::from_html(changed.as_bytes(), None, receipt).is_err());
        let mut archive = Archive::new();
        archive
            .insert(Release::from_html(MARCH_2023.as_bytes(), None, receipt).unwrap())
            .unwrap();
        archive.releases[0].usd_millions = 67;
        assert!(Archive::read(&serde_json::to_vec(&archive).unwrap()).is_err());
    }

    #[test]
    fn opens_and_merges_the_published_march_archive() {
        let sample = include_bytes!("../../../fixtures/primary-credit/fed-march-2023.json");
        let mut archive = Archive::read(sample).unwrap();
        let unchanged = archive.clone();
        archive.merge(Archive::read(sample).unwrap()).unwrap();
        assert_eq!(archive, unchanged);
        assert_eq!(archive.releases.len(), 3);
        let before = archive
            .as_of(parse_cutoff("2023-03-16T20:29:59Z").unwrap(), Clock::Public)
            .unwrap();
        assert_eq!(before.releases[0].release.usd_millions, 4_581);
        let after = archive
            .as_of(parse_cutoff("2023-03-16T20:30:00Z").unwrap(), Clock::Public)
            .unwrap();
        assert_eq!(after.releases[0].release.usd_millions, 152_853);
    }

    #[test]
    fn calendar_alias_preserves_the_edition_and_conservative_clock() {
        let receipt = parse_cutoff("2026-11-28").unwrap();
        let revised = MARCH_2020.replace(
            "Release Date: March 19, 2020",
            "Release Date: March 20, 2020",
        );
        assert!(Release::from_html(revised.as_bytes(), Some(date("2020-03-19")), receipt).is_err());
        let release =
            Release::from_calendar_html(revised.as_bytes(), date("2020-03-19"), receipt).unwrap();
        assert_eq!(release.released_on, date("2020-03-20"));
        assert_eq!(release.clock_note, Some(ClockNote::RevisedCoverDate));
        assert_eq!(release.published_at, None);
        assert_eq!(release.source_url(), format!("{ARCHIVE_URL}20200319/"));
        assert_eq!(
            release.public_by(),
            parse_cutoff("2020-03-21T04:00:00Z").unwrap()
        );
    }

    #[test]
    fn timezone_word_case_is_flexible_and_inconsistent_zones_are_visible() {
        let receipt = parse_cutoff("2026-11-28").unwrap();
        let eastern_capitalized = MARCH_2023.replace("Eastern time", "Eastern Time");
        let release = Release::from_html(eastern_capitalized.as_bytes(), None, receipt).unwrap();
        assert_eq!(
            release.published_at,
            Some(parse_cutoff("2023-03-16T20:30:00Z").unwrap())
        );
        let source_zone_conflict = MARCH_2020.replace("P.M. EDT", "P.M. EST");
        let release = Release::from_html(source_zone_conflict.as_bytes(), None, receipt).unwrap();
        assert_eq!(release.clock_note, Some(ClockNote::InconsistentTimeZone));
        assert_eq!(release.published_at, None);
        assert_eq!(
            release.public_by(),
            parse_cutoff("2020-03-20T04:00:00Z").unwrap()
        );
    }
}
