use anyhow::{Context, Result, ensure};
use beacon_core::news::Headline;
use chrono::DateTime;
use serde::Deserialize;

#[derive(Deserialize)]
enum Document {
    #[serde(rename = "rss")]
    Rss {
        #[serde(rename = "@version")]
        version: String,
        channel: Channel,
    },
}

#[derive(Deserialize)]
struct Channel {
    #[serde(default, rename = "item")]
    items: Vec<FeedItem>,
}

#[derive(Deserialize)]
struct FeedItem {
    title: String,
    link: String,
    #[serde(rename = "pubDate")]
    published: String,
}

pub fn parse(bytes: &[u8]) -> Result<Vec<Headline>> {
    let xml = std::str::from_utf8(bytes).context("Read the feed as UTF-8")?;
    ensure!(
        !xml.contains("<!DOCTYPE"),
        "The official feed contained an unexpected XML declaration."
    );
    let mut reader = quick_xml::de::Deserializer::from_str(xml.trim());
    let Document::Rss { version, channel } =
        Document::deserialize(&mut reader).context("Read the official RSS feed")?;
    ensure!(
        version == "2.0" && reader.is_empty(),
        "The official feed did not match the expected RSS format."
    );
    channel
        .items
        .into_iter()
        .map(|row| {
            Ok(Headline {
                title: row.title.split_whitespace().collect::<Vec<_>>().join(" "),
                url: row.link.trim().to_owned(),
                published_at: DateTime::parse_from_rfc2822(row.published.trim())
                    .context("Read the time on an official release")?
                    .to_utc(),
            })
        })
        .collect()
}
