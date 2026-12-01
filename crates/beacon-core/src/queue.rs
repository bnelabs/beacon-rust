use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::ingest::normalized_float;
use crate::model::{validate_amount, validate_text};
use crate::scenario::{self, Case, Method};
use crate::{Assumptions, Result, Run, Vintage, digest, invalid};

#[derive(Debug, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Request {
    Clearing(Box<ClearingRequest>),
    Scenario(Box<ScenarioRequest>),
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ClearingRequest {
    pub inputs: Vintage,
    pub assumptions: Assumptions,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ScenarioRequest {
    #[serde(with = "json_document")]
    pub scenario: Case,
}

impl Request {
    pub fn new(inputs: Vintage, mut assumptions: Assumptions) -> Result<Self> {
        if let Some(change) = &mut assumptions.endowment_override {
            change.amount = normalized_float(change.amount);
        }
        let request = Self::Clearing(Box::new(ClearingRequest {
            inputs,
            assumptions,
        }));
        request.verify()?;
        Ok(request)
    }

    pub fn scenario(case: Case) -> Result<Self> {
        let request = Self::Scenario(Box::new(ScenarioRequest { scenario: case }));
        request.verify()?;
        Ok(request)
    }

    pub fn description(&self) -> (&str, Option<DateTime<Utc>>, Option<Method>) {
        match self {
            Self::Clearing(request) => (
                &request.inputs.manifest.title,
                Some(request.inputs.as_of),
                None,
            ),
            Self::Scenario(request) => (
                request.scenario.method.label(),
                None,
                Some(request.scenario.method),
            ),
        }
    }

    pub fn calculate(self) -> Result<Output> {
        self.verify()?;
        match self {
            Self::Clearing(request) => Ok(Output::Clearing(Box::new(Run::new(
                request.inputs,
                request.assumptions,
            )?))),
            Self::Scenario(request) => {
                let case_sha256 = digest(&request.scenario)?;
                let method = request.scenario.method;
                let report = serde_json::to_value(request.scenario.run()?)?;
                Ok(Output::Scenario(Box::new(ScenarioOutput {
                    case_sha256,
                    method,
                    report,
                })))
            }
        }
    }

    pub fn sha256(&self) -> Result<String> {
        digest(self)
    }

    pub fn verify(&self) -> Result<()> {
        match self {
            Self::Clearing(request) => request.verify(),
            Self::Scenario(request) => request.scenario.validate(),
        }
    }
}

impl ClearingRequest {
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
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Entry {
    pub id: u64,
    pub idempotency_key: String,
    pub request_sha256: String,
    pub dataset_title: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cutoff: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
    pub retry_of: Option<u64>,
    pub state: State,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scenario_method: Option<Method>,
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
    pub result: Option<Output>,
}

impl Job {
    pub fn verify(&self) -> Result<()> {
        self.request.verify()?;
        let entry = &self.entry;
        let (title, cutoff, method) = self.request.description();
        validate_text("Idempotency key", &entry.idempotency_key)?;
        let started_at = entry.state.started_at();
        if entry.id == 0
            || entry.idempotency_key.len() > 256
            || entry.retry_of.is_some_and(|id| id == 0 || id >= entry.id)
            || entry.request_sha256 != self.request.sha256()?
            || entry.dataset_title != title
            || entry.cutoff != cutoff
            || entry.scenario_method != method
            || started_at.is_some_and(|start| start < entry.created_at)
            || entry
                .state
                .finished_at()
                .is_some_and(|end| end < started_at.unwrap_or(entry.created_at))
        {
            return Err(invalid("A stored job has inconsistent inputs or timing."));
        }
        match (&entry.state, &self.result) {
            (State::Completed { result_sha256, .. }, Some(result))
                if *result_sha256 == result.sha256()? =>
            {
                result.verify_for(&self.request)
            }
            (State::Completed { .. }, _) | (_, Some(_)) => {
                Err(invalid("A stored job has inconsistent result evidence."))
            }
            (_, None) => Ok(()),
        }
    }

    pub fn replay(self) -> Result<Replayed> {
        self.verify()?;
        let result = self
            .result
            .ok_or_else(|| invalid("No result is available for this job."))?;
        match (self.request, result) {
            (_, Output::Clearing(run)) => Ok(Replayed::Clearing(Box::new(run.replay()?))),
            (Request::Scenario(request), Output::Scenario(result)) => {
                let report = request.scenario.run()?;
                if serde_json::to_value(&report)? != result.report {
                    return Err(invalid("The scenario result differs from the saved case."));
                }
                Ok(Replayed::Scenario {
                    method: result.method,
                    report,
                })
            }
            _ => Err(invalid("The job and result use different calculations.")),
        }
    }
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Output {
    Clearing(Box<Run>),
    Scenario(Box<ScenarioOutput>),
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ScenarioOutput {
    pub case_sha256: String,
    pub method: Method,
    #[serde(with = "json_document")]
    pub report: serde_json::Value,
}

impl Output {
    pub fn sha256(&self) -> Result<String> {
        digest(self)
    }

    pub fn verify_for(&self, request: &Request) -> Result<()> {
        match (request, self) {
            (Request::Clearing(request), Self::Clearing(run))
                if run.inputs == request.inputs && run.assumptions == request.assumptions =>
            {
                Ok(())
            }
            (Request::Scenario(request), Self::Scenario(result))
                if result.method == request.scenario.method
                    && result.case_sha256 == digest(&request.scenario)?
                    && result.report.is_object() =>
            {
                Ok(())
            }
            _ => Err(invalid("The result does not match the saved job inputs.")),
        }
    }
}

pub enum Replayed {
    Clearing(Box<Run>),
    Scenario {
        method: Method,
        report: scenario::Report,
    },
}

// A browser may parse the job envelope before sending it back to Rust. Keep the
// scenario documents intact, including floating-point notation and 64-bit seeds.
mod json_document {
    use serde::{Deserialize, Deserializer, Serialize, Serializer, de::DeserializeOwned};

    pub(super) fn serialize<T: Serialize, S: Serializer>(
        value: &T,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        let text = serde_json::to_string(value).map_err(serde::ser::Error::custom)?;
        serializer.serialize_str(&text)
    }

    pub(super) fn deserialize<'de, T: DeserializeOwned, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<T, D::Error> {
        let text = String::deserialize(deserializer)?;
        serde_json::from_str(&text).map_err(serde::de::Error::custom)
    }
}
