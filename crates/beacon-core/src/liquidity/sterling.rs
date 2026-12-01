use super::sources::{Observation, Signal};
use crate::{Result, invalid};
use chrono::{Datelike, NaiveDate};

pub const SONIA_ATTRIBUTION: &str = "SONIA and/or SONIA Compounded Index data licensed under the Open Government Licence v3.0 and copyright the Governor and Company of the Bank of England.";
pub(super) const ENDPOINT: &str =
    "https://www.bankofengland.co.uk/boeapps/database/_iadb-fromshowcolumns.asp";
const KEYS: &str = "IUDSOIA,IUDZLS6,IUDZLS7,IUDZLS8,IUDZLS9,IUDZLT2,IUDBEDR";
pub(super) const SIGNALS: [Signal; 7] = [
    Signal::Sonia,
    Signal::SoniaP10,
    Signal::SoniaP25,
    Signal::SoniaP75,
    Signal::SoniaP90,
    Signal::SoniaVolume,
    Signal::BoeBankRate,
];

pub(super) fn query(from: NaiveDate, through: NaiveDate) -> String {
    format!(
        "csv.x=yes&Datefrom={}&Dateto={}&SeriesCodes={KEYS}&CSVF=TN&UsingCodes=Y&VPD=Y",
        from.format("%d/%b/%Y"),
        through.format("%d/%b/%Y")
    )
}

pub(super) fn parse(raw: &[u8]) -> Result<Vec<Observation>> {
    let mut reader = csv::ReaderBuilder::new()
        .trim(csv::Trim::All)
        .from_reader(raw);
    let header = reader
        .headers()
        .map_err(|_| invalid("The Bank of England funding CSV header could not be read."))?;
    if !header
        .iter()
        .eq(std::iter::once("DATE").chain(KEYS.split(',')))
    {
        return Err(invalid(
            "The Bank of England funding CSV returned different series.",
        ));
    }
    let mut observations = Vec::new();
    for row in reader.records() {
        let row = row.map_err(|_| invalid("A Bank of England funding row could not be read."))?;
        let day = NaiveDate::parse_from_str(&row[0], "%d %b %Y")
            .map_err(|_| invalid("A Bank of England funding row has an invalid date."))?;
        if day.weekday().number_from_monday() > 5 {
            return Err(invalid(
                "The Bank of England reported a funding row on a weekend.",
            ));
        }
        for (signal, field) in SIGNALS.iter().copied().zip(row.iter().skip(1)) {
            let value = match field {
                "" | ".." | "N/A" => None,
                _ => Some(
                    field
                        .parse()
                        .map_err(|_| invalid("A Bank of England funding value is invalid."))?,
                ),
            };
            observations.push(Observation { day, signal, value });
        }
    }
    Ok(observations)
}
