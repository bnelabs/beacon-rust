use super::{Market, Selection, date, sterling};
use crate::{Result, invalid, sha256, valid_sha256};
use chrono::{DateTime, Datelike, NaiveDate, Utc};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

pub const MAX_RESPONSE_BYTES: usize = 2 * 1024 * 1024;

#[derive(Clone, Copy, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Source {
    UsSecured,
    UsUnsecured,
    EuroFunding,
    EuroPolicy,
    Sterling,
}

impl Source {
    pub fn market(self) -> Market {
        match self {
            Self::UsSecured | Self::UsUnsecured => Market::Us,
            Self::EuroFunding | Self::EuroPolicy => Market::EuroArea,
            Self::Sterling => Market::UnitedKingdom,
        }
    }

    pub(super) fn signals(self) -> &'static [Signal] {
        match self {
            Self::UsSecured => &[
                Signal::Sofr,
                Signal::SofrTail,
                Signal::SofrVolume,
                Signal::Tgcr,
            ],
            Self::UsUnsecured => &[Signal::Effr, Signal::EffrTail, Signal::Obfr],
            Self::EuroFunding => &[
                Signal::Estr,
                Signal::EstrP25,
                Signal::EstrP75,
                Signal::EstrVolume,
                Signal::EstrBanks,
                Signal::EstrConcentration,
                Signal::EstrContingency,
            ],
            Self::EuroPolicy => &[Signal::EcbDeposit],
            Self::Sterling => &sterling::SIGNALS,
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Signal {
    Sofr,
    SofrTail,
    SofrVolume,
    Tgcr,
    Effr,
    EffrTail,
    Obfr,
    Estr,
    EstrP25,
    EstrP75,
    EstrVolume,
    EstrBanks,
    EstrConcentration,
    EstrContingency,
    EcbDeposit,
    Sonia,
    SoniaP10,
    SoniaP25,
    SoniaP75,
    SoniaP90,
    SoniaVolume,
    BoeBankRate,
}

impl Signal {
    fn valid(self, value: f64) -> bool {
        match self {
            Self::SofrVolume | Self::EstrVolume => (0.01..=1.0e12).contains(&value),
            Self::SoniaVolume => value.fract() == 0.0 && (0.0..=1.0e9).contains(&value),
            Self::EstrBanks => (1.0..=1.0e6).contains(&value) && value.fract() == 0.0,
            Self::EstrConcentration | Self::SofrTail | Self::EffrTail => {
                (0.0..=100.0).contains(&value)
            }
            Self::EstrContingency => value == 0.0 || value == 1.0,
            _ => (-100.0..=100.0).contains(&value),
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Part {
    pub source: Source,
    pub from: NaiveDate,
    pub through: NaiveDate,
}

impl Part {
    fn check(&self) -> Result<()> {
        let year_difference = self.through.year() - self.from.year();
        let maximum_difference = if self.source == Source::Sterling {
            11
        } else {
            0
        };
        if self.from < self.source.market().first_day()
            || self.through < self.from
            || year_difference > maximum_difference
            || (self.source == Source::UsSecured
                && self.from.month0() / 6 != self.through.month0() / 6)
        {
            return Err(invalid(
                "A funding data request has unsupported dates or spans too many years.",
            ));
        }
        Ok(())
    }

    fn request(&self) -> Request {
        let (label, url, accept) = match self.source {
            Source::UsSecured => (
                "New York Fed · Secured funding",
                "https://markets.newyorkfed.org/api/rates/secured/all/search.json",
                "application/json",
            ),
            Source::UsUnsecured => (
                "New York Fed · Unsecured funding",
                "https://markets.newyorkfed.org/api/rates/unsecured/all/search.json",
                "application/json",
            ),
            Source::EuroFunding => (
                "European Central Bank · Euro short-term rate",
                "https://data-api.ecb.europa.eu/service/data/EST/B.EU000A2X2A25.WT+R25+R75+TT+NB+VL+CM",
                "text/csv",
            ),
            Source::EuroPolicy => (
                "European Central Bank · Deposit facility",
                "https://data-api.ecb.europa.eu/service/data/FM/D.U2.EUR.4F.KR.DFR.LEV",
                "text/csv",
            ),
            Source::Sterling => (
                "Bank of England · Sterling overnight funding",
                sterling::ENDPOINT,
                "text/csv",
            ),
        };
        let query = if self.source.market() == Market::Us {
            format!(
                "startDate={}&endDate={}&type=all",
                self.from.format("%m/%d/%Y"),
                self.through.format("%m/%d/%Y")
            )
        } else if self.source == Source::Sterling {
            sterling::query(self.from, self.through)
        } else {
            format!(
                "startPeriod={}&endPeriod={}&format=csvdata",
                self.from, self.through
            )
        };
        Request {
            part: *self,
            market: self.source.market(),
            label,
            url: format!("{url}?{query}"),
            accept,
            max_bytes: MAX_RESPONSE_BYTES,
        }
    }
}

#[derive(Debug, Serialize)]
pub struct Request {
    pub part: Part,
    pub market: Market,
    pub label: &'static str,
    pub url: String,
    pub accept: &'static str,
    pub max_bytes: usize,
}

pub fn plan(selection: &Selection) -> Result<Vec<Request>> {
    selection.validate()?;
    let mut requests = Vec::new();
    for &market in &selection.markets {
        let start = selection.from.max(market.first_day());
        if start > selection.through {
            continue;
        }
        let sources = match market {
            Market::Us => [Source::UsSecured, Source::UsUnsecured],
            Market::EuroArea => [Source::EuroFunding, Source::EuroPolicy],
            Market::UnitedKingdom => {
                requests.push(
                    Part {
                        source: Source::Sterling,
                        from: start,
                        through: selection.through,
                    }
                    .request(),
                );
                continue;
            }
        };
        for year in start.year()..=selection.through.year() {
            let from = start.max(date(year, 1, 1));
            let through = selection.through.min(date(year, 12, 31));
            for source in sources {
                // The secured endpoint includes auxiliary series and caps a response at 1,000 rows.
                let midyear = date(year, 6, 30);
                if source == Source::UsSecured && from <= midyear && through > midyear {
                    requests.push(
                        Part {
                            source,
                            from,
                            through: midyear,
                        }
                        .request(),
                    );
                    requests.push(
                        Part {
                            source,
                            from: date(year, 7, 1),
                            through,
                        }
                        .request(),
                    );
                } else {
                    requests.push(
                        Part {
                            source,
                            from,
                            through,
                        }
                        .request(),
                    );
                }
            }
        }
    }
    if requests.is_empty() {
        return Err(invalid(
            "Choose dates within the selected markets’ published history.",
        ));
    }
    Ok(requests)
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Observation {
    pub day: NaiveDate,
    pub signal: Signal,
    pub value: Option<f64>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Batch {
    pub part: Part,
    pub retrieved_at: DateTime<Utc>,
    pub raw_sha256: String,
    pub observations: Vec<Observation>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub published_copy: Option<PublishedCopy>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct PublishedCopy {
    pub from: NaiveDate,
    pub through: NaiveDate,
    pub retrieved_at: DateTime<Utc>,
}

impl Batch {
    pub fn collect(part: Part, raw: &[u8], retrieved_at: DateTime<Utc>) -> Result<Self> {
        part.check()?;
        if raw.len() > MAX_RESPONSE_BYTES {
            return Err(invalid(
                "The funding source response exceeded the size limit.",
            ));
        }
        let mut observations = match part.source {
            Source::UsSecured | Source::UsUnsecured => parse_nyfed(part.source, raw)?,
            Source::EuroFunding | Source::EuroPolicy => parse_ecb(part.source, raw)?,
            Source::Sterling => sterling::parse(raw)?,
        };
        observations.sort_by_key(|record| (record.day, record.signal));
        let batch = Self {
            part,
            retrieved_at,
            raw_sha256: sha256(raw),
            observations,
            published_copy: None,
        };
        batch.validate()?;
        Ok(batch)
    }

    pub fn collect_sterling_copy(
        part: Part,
        raw: &[u8],
        expected_sha256: &str,
        copy: PublishedCopy,
        retrieved_at: DateTime<Utc>,
    ) -> Result<Self> {
        let source = Part {
            source: Source::Sterling,
            from: copy.from,
            through: copy.through,
        };
        let mut batch = Self::collect(source, raw, copy.retrieved_at)?;
        if batch.raw_sha256 != expected_sha256 {
            return Err(invalid(
                "The Bank of England source copy's checksum differs.",
            ));
        }
        batch.part = part;
        batch.retrieved_at = retrieved_at;
        batch.published_copy = Some(copy);
        batch
            .observations
            .retain(|row| (part.from..=part.through).contains(&row.day));
        batch.validate()?;
        Ok(batch)
    }

    pub(super) fn validate(&self) -> Result<()> {
        self.part.check()?;
        let days = (self.part.through - self.part.from).num_days() as usize + 1;
        if !valid_sha256(&self.raw_sha256)
            || self.part.through > self.retrieved_at.date_naive()
            || self.observations.len() > days * self.part.source.signals().len()
        {
            return Err(invalid(
                "The funding data batch has an invalid checksum, receipt time or row count.",
            ));
        }
        if let Some(copy) = &self.published_copy
            && (self.part.source != Source::Sterling
                || copy.from < Market::UnitedKingdom.first_day()
                || self.part.from < copy.from
                || self.part.through > copy.through
                || copy.through > copy.retrieved_at.date_naive()
                || copy.retrieved_at > self.retrieved_at
                || copy.through.year() - copy.from.year() > 11)
        {
            return Err(invalid(format!(
                "The Bank of England source copy covers {} through {}. Choose dates inside the available range.",
                copy.from, copy.through
            )));
        }
        let mut previous = None;
        for record in &self.observations {
            let key = (record.day, record.signal);
            if previous.is_some_and(|previous| previous >= key) {
                return Err(invalid(
                    "A funding data batch has a repeated or out-of-order series date.",
                ));
            }
            if record.day < self.part.from
                || record.day > self.part.through
                || !self.part.source.signals().contains(&record.signal)
                || record
                    .value
                    .is_some_and(|value| !record.signal.valid(value))
            {
                return Err(invalid(
                    "A funding observation has an unexpected series, date or value.",
                ));
            }
            previous = Some(key);
        }
        Ok(())
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct NyFedResponse {
    ref_rates: Vec<NyFedRow>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct NyFedRow {
    effective_date: NaiveDate,
    #[serde(rename = "type")]
    kind: String,
    #[serde(default, deserialize_with = "nyfed_value")]
    percent_rate: Option<f64>,
    #[serde(default, deserialize_with = "nyfed_value")]
    percent_percentile25: Option<f64>,
    #[serde(default, deserialize_with = "nyfed_value")]
    percent_percentile99: Option<f64>,
    #[serde(default, deserialize_with = "nyfed_value")]
    volume_in_billions: Option<f64>,
}

#[derive(Deserialize)]
enum NyFedMissing {
    #[serde(rename = "NA")]
    Unavailable,
}

fn nyfed_value<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> std::result::Result<Option<f64>, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Field {
        Number(f64),
        Missing(NyFedMissing),
    }
    Ok(match Option::<Field>::deserialize(deserializer)? {
        Some(Field::Number(value)) => Some(value),
        Some(Field::Missing(NyFedMissing::Unavailable)) | None => None,
    })
}

fn parse_nyfed(source: Source, raw: &[u8]) -> Result<Vec<Observation>> {
    use Signal::{Effr, EffrTail, Obfr, Sofr, SofrTail, SofrVolume, Tgcr};
    let response: NyFedResponse = serde_json::from_slice(raw)
        .map_err(|_| invalid("The New York Fed response has an unexpected rate or date format."))?;
    if source == Source::UsSecured && response.ref_rates.len() >= 1_000 {
        return Err(invalid("The New York Fed response reached its row limit."));
    }
    let mut observed_keys = BTreeSet::new();
    let mut observations = Vec::new();
    for row in response.ref_rates {
        if !observed_keys.insert((row.effective_date, row.kind.clone())) {
            return Err(invalid(
                "The New York Fed returned the same series date twice.",
            ));
        }
        let tail = row
            .percent_percentile99
            .zip(row.percent_percentile25)
            .map(|(high, low)| high - low);
        let mut add = |signal, value: Option<f64>| {
            observations.push(Observation {
                day: row.effective_date,
                signal,
                value,
            });
        };
        match (source, row.kind.as_str()) {
            (Source::UsSecured, "SOFR") => {
                add(Sofr, row.percent_rate);
                add(SofrTail, tail);
                add(SofrVolume, row.volume_in_billions);
            }
            (Source::UsSecured, "TGCR") => add(Tgcr, row.percent_rate),
            (Source::UsUnsecured, "EFFR") => {
                add(Effr, row.percent_rate);
                add(EffrTail, tail);
            }
            (Source::UsUnsecured, "OBFR") => add(Obfr, row.percent_rate),
            (Source::UsSecured, "BGCR" | "SOFRAI" | "SOFRINDEX") => {}
            _ => {
                return Err(invalid(
                    "The New York Fed returned an unexpected funding series.",
                ));
            }
        }
    }
    Ok(observations)
}

#[derive(Deserialize)]
struct EcbRow {
    #[serde(rename = "KEY")]
    key: String,
    #[serde(rename = "TIME_PERIOD")]
    day: NaiveDate,
    #[serde(rename = "OBS_VALUE")]
    value: Option<f64>,
    #[serde(rename = "OBS_STATUS")]
    status: String,
    #[serde(rename = "CONF_STATUS", alias = "OBS_CONF")]
    confidentiality: String,
    #[serde(rename = "UNIT_MEASURE", alias = "UNIT")]
    unit: String,
    #[serde(rename = "UNIT_MULT")]
    multiplier: u8,
}

fn parse_ecb(source: Source, raw: &[u8]) -> Result<Vec<Observation>> {
    use Signal::{
        EcbDeposit, Estr, EstrBanks, EstrConcentration, EstrContingency, EstrP25, EstrP75,
        EstrVolume,
    };
    let mut csv = csv::Reader::from_reader(raw);
    let columns = csv
        .headers()
        .map_err(|_| invalid("The ECB response has an invalid CSV header."))?;
    let (confidence, unit) = if source == Source::EuroPolicy {
        ("OBS_CONF", "UNIT")
    } else {
        ("CONF_STATUS", "UNIT_MEASURE")
    };
    let required = [
        "KEY",
        "TIME_PERIOD",
        "OBS_VALUE",
        "OBS_STATUS",
        confidence,
        unit,
        "UNIT_MULT",
    ];
    if !required
        .iter()
        .all(|name| columns.iter().any(|column| column == *name))
    {
        return Err(invalid(
            "The ECB response is missing a required funding column.",
        ));
    }
    let mut observations = Vec::new();
    for row in csv.deserialize::<EcbRow>() {
        let row = row.map_err(|_| {
            invalid("The ECB response has an unexpected column, value or date format.")
        })?;
        let (signal, unit, multiplier) = match (source, row.key.as_str()) {
            (Source::EuroFunding, "EST.B.EU000A2X2A25.WT") => (Estr, "PC", 0),
            (Source::EuroFunding, "EST.B.EU000A2X2A25.R25") => (EstrP25, "PC", 0),
            (Source::EuroFunding, "EST.B.EU000A2X2A25.R75") => (EstrP75, "PC", 0),
            (Source::EuroFunding, "EST.B.EU000A2X2A25.TT") => (EstrVolume, "EUR", 6),
            (Source::EuroFunding, "EST.B.EU000A2X2A25.NB") => (EstrBanks, "_Z", 0),
            (Source::EuroFunding, "EST.B.EU000A2X2A25.VL") => (EstrConcentration, "PC", 0),
            (Source::EuroFunding, "EST.B.EU000A2X2A25.CM") => (EstrContingency, "_Z", 0),
            (Source::EuroPolicy, "FM.D.U2.EUR.4F.KR.DFR.LEV") => (EcbDeposit, "PCPA", 0),
            _ => return Err(invalid("The ECB returned an unexpected funding series.")),
        };
        if row.unit != unit || row.multiplier != multiplier {
            return Err(invalid(format!(
                "The ECB changed the unit for {}.",
                row.key
            )));
        }
        let value = if row.status == "A" && row.confidentiality == "F" {
            row.value
        } else {
            None
        };
        observations.push(Observation {
            day: row.day,
            signal,
            value,
        });
    }
    Ok(observations)
}

pub(super) fn group(
    batches: &[Batch],
    market: Market,
) -> BTreeMap<NaiveDate, BTreeMap<Signal, Option<f64>>> {
    let mut days = BTreeMap::<NaiveDate, BTreeMap<Signal, Option<f64>>>::new();
    for batch in batches
        .iter()
        .filter(|batch| batch.part.source.market() == market)
    {
        for row in &batch.observations {
            days.entry(row.day)
                .or_default()
                .insert(row.signal, row.value);
        }
    }
    days
}
