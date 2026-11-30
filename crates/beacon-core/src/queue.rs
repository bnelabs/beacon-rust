use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::ingest::normalized_float;
use crate::model::{validate_amount, validate_text};
use crate::{Assumptions, Result, Run, Vintage, digest, invalid};

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    pub inputs: Vintage,
    pub assumptions: Assumptions,
}

impl Request {
    pub fn new(inputs: Vintage, mut assumptions: Assumptions) -> Result<Self> {
        if let Some(change) = &mut assumptions.endowment_override {
            change.amount = normalized_float(change.amount);
        }
        let request = Self {
            inputs,
            assumptions,
        };
        request.verify()?;
        Ok(request)
    }

    fn verify(&self) -> Result<()> {
        self.inputs.certify()?;
        let network = self
            .inputs
            .network
            .as_ref()
            .ok_or_else(|| invalid("The cutoff has no certified network for clearing."))?;
        if let Some(change) = &self.assumptions.endowment_override {
            validate_amount("Override amount", change.amount)?;
            if !network
                .data
                .endowments
                .iter()
                .any(|row| row.institution == change.institution)
            {
                return Err(invalid(
                    "The override institution is missing from the certified network.",
                ));
            }
        }
        Ok(())
    }

    pub fn sha256(&self) -> Result<String> {
        digest(self)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Entry {
    pub id: u64,
    pub idempotency_key: String,
    pub request_sha256: String,
    pub dataset_title: String,
    pub cutoff: DateTime<Utc>,
    pub created_at: DateTime<Utc>,
    pub retry_of: Option<u64>,
    pub state: State,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case", deny_unknown_fields)]
pub enum State {
    Queued,
    Running {
        started_at: DateTime<Utc>,
    },
    Interrupted {
        started_at: DateTime<Utc>,
        finished_at: DateTime<Utc>,
    },
    Canceled {
        started_at: Option<DateTime<Utc>>,
        finished_at: DateTime<Utc>,
    },
    Failed {
        started_at: DateTime<Utc>,
        finished_at: DateTime<Utc>,
        message: String,
    },
    Completed {
        started_at: DateTime<Utc>,
        finished_at: DateTime<Utc>,
        result_sha256: String,
    },
}

impl State {
    pub fn label(&self) -> &'static str {
        match self {
            Self::Queued => "Queued",
            Self::Running { .. } => "Running",
            Self::Interrupted { .. } => "Interrupted",
            Self::Canceled { .. } => "Canceled",
            Self::Failed { .. } => "Failed",
            Self::Completed { .. } => "Completed",
        }
    }

    pub fn started_at(&self) -> Option<DateTime<Utc>> {
        match self {
            Self::Queued => None,
            Self::Canceled { started_at, .. } => *started_at,
            Self::Running { started_at }
            | Self::Interrupted { started_at, .. }
            | Self::Failed { started_at, .. }
            | Self::Completed { started_at, .. } => Some(*started_at),
        }
    }

    pub fn finished_at(&self) -> Option<DateTime<Utc>> {
        match self {
            Self::Queued | Self::Running { .. } => None,
            Self::Interrupted { finished_at, .. }
            | Self::Canceled { finished_at, .. }
            | Self::Failed { finished_at, .. }
            | Self::Completed { finished_at, .. } => Some(*finished_at),
        }
    }

    pub fn can_retry(&self) -> bool {
        matches!(
            self,
            Self::Interrupted { .. } | Self::Canceled { .. } | Self::Failed { .. }
        )
    }
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Job {
    pub entry: Entry,
    pub request: Request,
    pub result: Option<Run>,
}

impl Job {
    pub fn verify(&self) -> Result<()> {
        self.request.verify()?;
        let entry = &self.entry;
        validate_text("Idempotency key", &entry.idempotency_key)?;
        let started_at = entry.state.started_at();
        if entry.id == 0
            || entry.idempotency_key.len() > 256
            || entry.retry_of.is_some_and(|id| id == 0 || id >= entry.id)
            || entry.request_sha256 != self.request.sha256()?
            || entry.dataset_title != self.request.inputs.manifest.title
            || entry.cutoff != self.request.inputs.as_of
            || started_at.is_some_and(|start| start < entry.created_at)
            || entry
                .state
                .finished_at()
                .is_some_and(|end| end < started_at.unwrap_or(entry.created_at))
        {
            return Err(invalid(
                "A stored clearing job has inconsistent inputs or timing.",
            ));
        }
        match (&entry.state, &self.result) {
            (State::Completed { result_sha256, .. }, Some(run))
                if run.inputs == self.request.inputs
                    && run.assumptions == self.request.assumptions
                    && *result_sha256 == run_sha256(run)? =>
            {
                Ok(())
            }
            (State::Completed { .. }, _) | (_, Some(_)) => Err(invalid(
                "A stored clearing job has inconsistent result evidence.",
            )),
            (_, None) => Ok(()),
        }
    }
}

pub fn run_sha256(run: &Run) -> Result<String> {
    digest(run)
}
