use scraper::{Html, Selector};

use super::{Feed, RawObservation, Window, pinned::PublicRequest, value};
use crate::{Result, invalid};

pub const FRED_GRAPH_LIMIT: usize = 512 * 1024;
const GRAPH_URL: &str = "https://fred.stlouisfed.org/graph/fredgraph.csv";

pub fn fred_graph_request(window: Window) -> Result<PublicRequest> {
    if window.from > window.through || (window.through - window.from).num_days() > 365 {
        return Err(invalid(
            "Choose an ordered FRED download range of up to 366 days.",
        ));
    }
    Ok(PublicRequest {
        url: GRAPH_URL,
        parameters: [
            ("id", Feed::FredRrp.contract().series_key.into()),
            ("cosd", window.from.to_string()),
            ("coed", window.through.to_string()),
        ]
        .into(),
        accept: "text/csv",
    })
}

pub(super) fn parse_graph(body: &[u8], metadata: &[u8]) -> Result<Vec<RawObservation>> {
    if body.len() > FRED_GRAPH_LIMIT || metadata.len() > FRED_GRAPH_LIMIT {
        return Err(invalid(
            "Each FRED public download must fit within 512 KiB.",
        ));
    }
    let contract = Feed::FredRrp.contract();
    let page =
        str::from_utf8(metadata).map_err(|_| invalid("The FRED series page is not UTF-8."))?;
    let document = Html::parse_document(page);
    let canonical = Selector::parse(r#"meta[property="og:url"]"#).expect("static FRED selector");
    let mut pages = document.select(&canonical);
    if pages.next().and_then(|tag| tag.attr("content")) != Some(contract.source_url)
        || pages.next().is_some()
    {
        return Err(invalid(
            "The FRED series page has the wrong identity. Use the original RRPONTSYD page.",
        ));
    }
    let notes = Selector::parse("#notes p").expect("static FRED notes selector");
    let labels: Vec<_> = document
        .select(&notes)
        .map(|node| {
            node.text()
                .collect::<String>()
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
        })
        .collect();
    if !labels
        .iter()
        .any(|label| label == "Units: Billions of US Dollars, Not Seasonally Adjusted")
        || !labels.iter().any(|label| label == "Frequency: Daily")
    {
        return Err(invalid(
            "The FRED series page has different units, adjustment or frequency.",
        ));
    }

    let mut csv = csv::Reader::from_reader(body);
    let headers = csv
        .headers()
        .map_err(|_| invalid("The FRED CSV header could not be read."))?;
    if !headers.iter().eq(["observation_date", contract.series_key]) {
        return Err(invalid("Use the original, untransformed RRPONTSYD CSV."));
    }
    csv.deserialize::<(chrono::NaiveDate, String)>()
        .map(|row| {
            let (period, cell) =
                row.map_err(|_| invalid("A FRED CSV row has an invalid date or layout."))?;
            Ok(RawObservation {
                period,
                value: repo_volume(&cell)?,
                published_at: None,
            })
        })
        .collect()
}

pub(super) fn repo_volume(cell: &str) -> Result<Option<f64>> {
    let value = value(cell)?;
    if value.is_some_and(|value| value < 0.0) {
        return Err(invalid(
            "FRED returned a negative overnight reverse repo volume.",
        ));
    }
    Ok(value)
}
