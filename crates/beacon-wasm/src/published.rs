use anyhow::{Result, ensure};
use beacon_core::monitoring::{Feed, ProviderBatch, Window};
use chrono::{DateTime, Utc};
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Snapshot {
    pub(super) schema_version: u16,
    pub(super) id: String,
    pub(super) retrieved_at: DateTime<Utc>,
    pub(super) sha256: String,
    pub(super) payload: String,
    pub(super) window: Option<Window>,
}

impl Snapshot {
    pub(super) fn parse(bytes: &[u8], id: &str, seen: DateTime<Utc>) -> Result<Self> {
        let snapshot: Self = serde_json::from_slice(bytes)?;
        ensure!(
            snapshot.schema_version == 1
                && snapshot.id == id
                && snapshot.retrieved_at <= seen
                && snapshot.payload.len() <= 512 * 1024,
            "The published snapshot does not match the requested source, version, or time."
        );
        Ok(snapshot)
    }

    pub(super) fn monitoring(self, feed: Feed) -> Result<ProviderBatch> {
        let Some(window) = self.window else {
            anyhow::bail!("The published source copy is missing its original request window.");
        };
        ensure!(
            window.through == self.retrieved_at.date_naive()
                && (0..=feed.contract().initial_days as i64)
                    .contains(&(window.through - window.from).num_days()),
            "The published dates do not match the source request."
        );
        Ok(
            ProviderBatch::parse(feed, window, self.payload.as_bytes(), None)?
                .with_hosted_receipt(self.retrieved_at, &self.sha256)?,
        )
    }
}
