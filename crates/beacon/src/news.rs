use std::path::Path;

use anyhow::{Context, Result, anyhow, ensure};
use beacon_core::news::{FEED_URL, Headline, View};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::monitoring::{provider_agent, response_body};
use crate::store::Store;

#[derive(Serialize)]
pub(crate) struct Refresh {
    pub added: usize,
    pub view: View,
}

pub(crate) fn views(db: &Path, cutoff: DateTime<Utc>) -> Result<View> {
    Ok(Store::open(db)?.news()?.as_of(cutoff))
}

pub(crate) fn refresh(db: &Path) -> Result<Refresh> {
    let response = provider_agent()
        .get(FEED_URL)
        .header("Accept", "application/rss+xml, application/xml, text/xml")
        .call();
    let bytes = response_body(response).map_err(|(_, detail)| anyhow!("{detail}"))?;
    let received = Utc::now();
    let items = parse(&bytes)?;
    let store = Store::open(db)?;
    let added = store.add_news(items, received)?;
    let view = store.news()?.as_of(Utc::now().max(received));
    Ok(Refresh { added, view })
}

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

fn parse(bytes: &[u8]) -> Result<Vec<Headline>> {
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

#[cfg(test)]
mod tests {
    use beacon_core::parse_cutoff;

    use super::*;

    const SAMPLE: &str = r#"<?xml version="1.0" encoding="utf-8"?>
        <rss version="2.0">
          <channel>
            <title>Synthetic policy releases</title>
            <item>
              <title>An example bank&#39;s policy &amp; outlook</title>
              <link>https://www.federalreserve.gov/newsevents/pressreleases/example.htm</link>
              <description><![CDATA[This text is not stored.]]></description>
              <pubDate><![CDATA[Mon, 06 Jan 2025 12:00:00 GMT]]></pubDate>
            </item>
            <item>
              <title>Example publication</title>
              <link>https://www.federalreserve.gov/newsevents/pressreleases/another.htm</link>
              <pubDate>Tue, 07 Jan 2025 09:00:00 GMT</pubDate>
            </item>
          </channel>
        </rss>
    "#;

    #[test]
    fn parses_official_shape_and_rejects_invalid_dates_and_documents() {
        let items = parse(SAMPLE.as_bytes()).unwrap();
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].title, "An example bank's policy & outlook");
        assert_eq!(
            items[0].published_at,
            parse_cutoff("2025-01-06T12:00:00Z").unwrap()
        );
        assert!(parse(SAMPLE.replace("06 Jan 2025", "99 Jan 2025").as_bytes()).is_err());
        assert!(parse(SAMPLE.replace("rss", "unexpected").as_bytes()).is_err());
        assert!(parse(format!("{SAMPLE}<extra/>").as_bytes()).is_err());
        assert!(
            parse(b"<!DOCTYPE rss SYSTEM \"dummy\"><rss version=\"2.0\"><channel/></rss>").is_err()
        );
    }

    #[test]
    fn cached_releases_survive_a_reopen_and_a_portable_backup() {
        let temporary = tempfile::tempdir().unwrap();
        let db = temporary.path().join("workspace.redb");
        let archive = temporary.path().join("backup.beacon-backup");
        let restored = temporary.path().join("restored.redb");
        let seen = parse_cutoff("2025-01-08T14:00:00Z").unwrap();
        let before = parse_cutoff("2025-01-08T13:59:59Z").unwrap();
        let items = parse(SAMPLE.as_bytes()).unwrap();
        let added = Store::open(&db).unwrap().add_news(items, seen).unwrap();
        assert_eq!(added, 2);
        assert!(views(&db, before).unwrap().releases.is_empty());
        let saved = views(&db, seen).unwrap().releases;
        assert_eq!(saved.len(), 2);
        assert!(saved.iter().all(|release| release.first_seen_at == seen));
        crate::backup::create(&db, &archive).unwrap();
        crate::backup::restore(&archive, &restored).unwrap();
        assert!(views(&restored, before).unwrap().releases.is_empty());
        assert_eq!(views(&restored, seen).unwrap().releases, saved);
    }
}
