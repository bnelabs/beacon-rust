use std::collections::{BTreeMap, BTreeSet};

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::{Result, invalid};

pub const SOURCE: &str = "Federal Reserve Board";
pub const FEED_ID: &str = "fed-monetary-policy";
pub const FEED_URL: &str = "https://www.federalreserve.gov/feeds/press_monetary.xml";
pub const SOURCE_PAGE: &str = "https://www.federalreserve.gov/feeds/feeds.htm";
const RELEASE_ORIGIN: &str = "https://www.federalreserve.gov/newsevents/pressreleases/";
const MAX_ITEMS: usize = 64;

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Headline {
    pub title: String,
    pub url: String,
    pub published_at: DateTime<Utc>,
}

impl Headline {
    fn validate(&self) -> Result<()> {
        let valid_url = self
            .url
            .strip_prefix(RELEASE_ORIGIN)
            .and_then(|link| link.strip_suffix(".htm"))
            .is_some_and(|file| {
                !file.is_empty()
                    && file.len() <= 128
                    && file
                        .bytes()
                        .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))
            });
        if !valid_url {
            return Err(invalid("A release link did not match the official feed."));
        }
        if self.title.trim().is_empty()
            || self.title.len() > 512
            || self.title.chars().any(char::is_control)
        {
            return Err(invalid("The official feed returned an invalid headline."));
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Release {
    pub headline: Headline,
    pub first_seen_at: DateTime<Utc>,
}

#[derive(Debug, Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct History {
    last_refresh_at: Option<DateTime<Utc>>,
    revisions: BTreeMap<String, Vec<Release>>,
}

#[derive(Debug, Serialize)]
pub struct View {
    pub source: &'static str,
    pub feed_url: &'static str,
    pub known_by: DateTime<Utc>,
    pub latest_refresh_at: Option<DateTime<Utc>>,
    pub releases: Vec<Release>,
}

impl History {
    pub fn is_empty(&self) -> bool {
        self.revisions.is_empty() && self.last_refresh_at.is_none()
    }

    pub fn accept(&mut self, items: Vec<Headline>, received: DateTime<Utc>) -> Result<usize> {
        if items.is_empty() || items.len() > MAX_ITEMS {
            return Err(invalid(
                "The official feed returned an unexpected number of releases.",
            ));
        }
        if self.last_refresh_at.is_some_and(|last| last >= received) {
            return Err(invalid(
                "This response is older than the saved update. Refresh again.",
            ));
        }
        let mut links = BTreeSet::new();
        for item in &items {
            item.validate()?;
            if !links.insert(item.url.as_str()) {
                return Err(invalid("The official feed repeated a release link."));
            }
        }

        let mut added = 0;
        for headline in items {
            let revisions = self.revisions.entry(headline.url.clone()).or_default();
            if revisions
                .last()
                .is_some_and(|item| item.headline == headline)
            {
                continue;
            }
            revisions.push(Release {
                headline,
                first_seen_at: received,
            });
            added += 1;
        }
        self.last_refresh_at = Some(received);
        Ok(added)
    }

    pub fn as_of(&self, cutoff: DateTime<Utc>) -> View {
        let mut releases: Vec<_> = self
            .revisions
            .values()
            .filter_map(|revisions| {
                revisions.iter().rev().find(|release| {
                    release.first_seen_at <= cutoff && release.headline.published_at <= cutoff
                })
            })
            .cloned()
            .collect();
        releases.sort_unstable_by(|a, b| {
            b.headline
                .published_at
                .cmp(&a.headline.published_at)
                .then_with(|| a.headline.url.cmp(&b.headline.url))
        });
        View {
            source: SOURCE,
            feed_url: FEED_URL,
            known_by: cutoff,
            latest_refresh_at: self.last_refresh_at.filter(|last| *last <= cutoff),
            releases,
        }
    }

    pub(crate) fn validate_stored(&self) -> Result<()> {
        if self.is_empty() {
            return Ok(());
        }
        let Some(last_refresh) = self.last_refresh_at.filter(|_| !self.revisions.is_empty()) else {
            return Err(invalid(
                "The release archive is missing its last update or headlines.",
            ));
        };
        for (url, revisions) in &self.revisions {
            if revisions.is_empty() {
                return Err(invalid(
                    "The release archive contains an empty list of updates.",
                ));
            }
            for release in revisions {
                release.headline.validate()?;
                if release.headline.url != *url || release.first_seen_at > last_refresh {
                    return Err(invalid(
                        "A saved headline disagrees with its link or receipt.",
                    ));
                }
            }
            if revisions.windows(2).any(|pair| {
                pair[0].first_seen_at >= pair[1].first_seen_at
                    || pair[0].headline == pair[1].headline
            }) {
                return Err(invalid(
                    "The saved headline updates are out of order or repeated.",
                ));
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use chrono::TimeDelta;

    use super::*;

    #[test]
    fn release_is_visible_after_publication_and_receipt_and_revisions_keep_original_receipt() {
        let published = crate::parse_cutoff("2025-01-06T12:00:00Z").unwrap();
        let seen = published + TimeDelta::hours(2);
        let refreshed = seen + TimeDelta::hours(1);
        let revised = refreshed + TimeDelta::hours(1);
        let second = TimeDelta::seconds(1);
        let first = Headline {
            title: "Synthetic policy announcement".into(),
            url: format!("{RELEASE_ORIGIN}example.htm"),
            published_at: published,
        };
        let mut history = History::default();
        assert_eq!(history.accept(vec![first.clone()], seen).unwrap(), 1);
        assert_eq!(history.accept(vec![first.clone()], refreshed).unwrap(), 0);
        assert_eq!(history.as_of(refreshed).releases[0].first_seen_at, seen);
        let revision = Headline {
            title: "Synthetic revised announcement".into(),
            ..first.clone()
        };
        assert_eq!(history.accept(vec![revision.clone()], revised).unwrap(), 1);
        assert!(history.as_of(seen - second).releases.is_empty());
        assert_eq!(history.as_of(revised - second).releases[0].headline, first);
        assert_eq!(history.as_of(revised).releases[0].headline, revision);
        assert!(history.accept(vec![first.clone()], refreshed).is_err());
        let later_release = Headline {
            published_at: revised + TimeDelta::hours(1),
            ..first.clone()
        };
        assert_eq!(
            history
                .accept(vec![later_release.clone()], revised + second)
                .unwrap(),
            1
        );
        assert_eq!(
            history.as_of(revised + second).releases[0].headline,
            revision
        );
        assert_eq!(
            history.as_of(later_release.published_at).releases[0].headline,
            later_release
        );
        history.validate_stored().unwrap();
    }

    #[test]
    fn invalid_batch_does_not_partially_change_history() {
        let seen = crate::parse_cutoff("2025-01-06").unwrap();
        let okay = Headline {
            title: "Synthetic announcement".into(),
            url: format!("{RELEASE_ORIGIN}example.htm"),
            published_at: seen,
        };
        let mut history = History::default();
        let bad = Headline {
            url: "https://example.invalid/announcement.htm".into(),
            ..okay.clone()
        };
        assert!(history.accept(vec![okay.clone(), bad], seen).is_err());
        assert!(history.accept(vec![okay.clone(), okay], seen).is_err());
        assert!(history.is_empty());
    }
}
