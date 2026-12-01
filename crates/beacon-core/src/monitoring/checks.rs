use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use super::{Health, Refresh, Window};
use crate::valid_sha256;

pub(super) const MAX_PROVIDER_CHECKS: usize = 512;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProviderCheck {
    pub refresh: Refresh,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub request_window: Option<Window>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub receipt: Option<CheckReceipt>,
}

impl ProviderCheck {
    pub(super) fn is_consistent(&self) -> bool {
        let refresh = &self.refresh;
        if refresh.finished_at < refresh.started_at
            || self
                .request_window
                .is_some_and(|window| window.from > window.through)
        {
            return false;
        }
        let Some(receipt) = &self.receipt else {
            return refresh.health != Health::Available || self.request_window.is_none();
        };
        refresh.health == Health::Available
            && self.request_window.is_some()
            && (refresh.started_at..=refresh.finished_at).contains(&receipt.received_at)
            && receipt
                .hosted_retrieved_at
                .is_none_or(|at| at <= receipt.received_at)
            && receipt.blank_periods <= receipt.represented_periods
            && receipt.inserted <= receipt.represented_periods
            && valid_sha256(&receipt.response_sha256)
            && receipt.metadata_sha256.as_deref().is_none_or(valid_sha256)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CheckReceipt {
    pub received_at: DateTime<Utc>,
    pub response_sha256: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub metadata_sha256: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hosted_retrieved_at: Option<DateTime<Utc>>,
    /// Periods the accepted response supplies inside the request window, including explicit blanks.
    pub represented_periods: usize,
    pub blank_periods: usize,
    pub inserted: usize,
}
