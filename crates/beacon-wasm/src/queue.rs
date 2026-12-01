use anyhow::{Context, Result, ensure};
use beacon_core::{
    Assumptions, Dataset, EndowmentOverride, parse_cutoff,
    queue::{Entry, Job, Output, Replayed, Request, State},
};
use chrono::{DateTime, Utc};
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Deserialize)]
#[serde(tag = "operation", rename_all = "snake_case", deny_unknown_fields)]
pub(super) enum Command {
    Add {
        entries: Vec<Entry>,
        dataset: Box<Dataset>,
        cutoff: String,
        starting_cash: Option<EndowmentOverride>,
    },
    AddScenario {
        entries: Vec<Entry>,
        case: String,
    },
    Retry {
        entries: Vec<Entry>,
        original: Box<Job>,
    },
    Start {
        job: Box<Job>,
    },
    Interrupt {
        job: Box<Job>,
    },
    Cancel {
        job: Box<Job>,
    },
    Calculate {
        request: Box<Request>,
    },
    Finish {
        job: Box<Job>,
        started: DateTime<Utc>,
        result: Option<Output>,
        failure: Option<String>,
    },
    Result {
        job: Box<Job>,
    },
}

pub(super) fn run(command: Command) -> Result<Value> {
    Ok(match command {
        Command::Add {
            entries,
            dataset,
            cutoff,
            starting_cash,
        } => {
            let request = Request::new(
                dataset.as_of(parse_cutoff(&cutoff)?),
                Assumptions {
                    endowment_override: starting_cash,
                },
            )?;
            let key = format!("request:{}", request.sha256()?);
            add(&entries, key, request, None)?
        }
        Command::AddScenario { entries, case } => {
            ensure!(
                case.len() <= 16 * 1024 * 1024,
                "Choose scenario inputs smaller than 16 MiB."
            );
            let request = Request::scenario(serde_json::from_str(&case)?)?;
            let key = format!("request:{}", request.sha256()?);
            add(&entries, key, request, None)?
        }
        Command::Retry { entries, original } => {
            original.verify()?;
            ensure!(
                original.entry.state.can_retry(),
                "Retry a failed, canceled or interrupted job."
            );
            let id = original.entry.id;
            add(&entries, format!("retry:{id}"), original.request, Some(id))?
        }
        Command::Start { mut job } => {
            job.verify()?;
            ensure!(
                matches!(job.entry.state, State::Queued),
                "This job is already claimed."
            );
            job.entry.state = State::Running {
                started_at: Utc::now().max(job.entry.created_at),
            };
            serde_json::to_value(job)?
        }
        Command::Interrupt { mut job } => {
            job.verify()?;
            let State::Running { started_at } = job.entry.state else {
                return Ok(Value::Null);
            };
            job.entry.state = State::Interrupted {
                started_at,
                finished_at: Utc::now().max(started_at),
            };
            serde_json::to_value(job)?
        }
        Command::Cancel { mut job } => {
            job.verify()?;
            ensure!(
                matches!(job.entry.state, State::Queued | State::Running { .. }),
                "Only a queued or running job can be canceled."
            );
            let started_at = job.entry.state.started_at();
            job.entry.state = State::Canceled {
                started_at,
                finished_at: Utc::now().max(started_at.unwrap_or(job.entry.created_at)),
            };
            serde_json::to_value(job)?
        }
        Command::Calculate { request } => serde_json::to_value(request.calculate()?)?,
        Command::Finish {
            mut job,
            started,
            result,
            failure,
        } => {
            job.verify()?;
            if !matches!(job.entry.state, State::Running { started_at } if started_at == started) {
                return Ok(Value::Null);
            }
            let finished_at = Utc::now().max(started);
            job.entry.state = match (result, failure) {
                (Some(result), None) => {
                    let result = match result {
                        Output::Clearing(run) => Output::Clearing(Box::new(run.replay()?)),
                        scenario @ Output::Scenario(_) => scenario,
                    };
                    result.verify_for(&job.request)?;
                    let result_sha256 = result.sha256()?;
                    job.result = Some(result);
                    State::Completed {
                        started_at: started,
                        finished_at,
                        result_sha256,
                    }
                }
                (None, Some(message)) => State::Failed {
                    started_at: started,
                    finished_at,
                    message: message.chars().take(1000).collect(),
                },
                _ => anyhow::bail!("A job needs exactly one result or failure."),
            };
            job.verify()?;
            serde_json::to_value(job)?
        }
        Command::Result { job } => {
            let case_json = match &job.request {
                Request::Scenario(request) => Some(serde_json::to_string(&request.scenario)?),
                Request::Clearing(_) => None,
            };
            match job.replay()? {
                Replayed::Clearing(report) => json!({"report": report}),
                Replayed::Scenario { method, report } => json!({
                    "method": method, "report_json": serde_json::to_string(&report)?, "case_json": case_json,
                }),
            }
        }
    })
}

fn add(entries: &[Entry], key: String, request: Request, retry_of: Option<u64>) -> Result<Value> {
    let request_sha256 = request.sha256()?;
    if let Some(existing) = entries.iter().find(|entry| entry.idempotency_key == key) {
        ensure!(
            existing.request_sha256 == request_sha256,
            "The saved job key belongs to different inputs."
        );
        return Ok(json!({"existing": existing.id}));
    }
    let id = entries
        .iter()
        .map(|entry| entry.id)
        .max()
        .unwrap_or_default()
        .checked_add(1)
        .filter(|&id| id <= 9_007_199_254_740_991)
        .context("Cannot create another browser job ID.")?;
    let (title, cutoff, scenario_method) = request.description();
    let job = Job {
        entry: Entry {
            id,
            idempotency_key: key,
            request_sha256,
            dataset_title: title.to_owned(),
            cutoff,
            scenario_method,
            created_at: Utc::now(),
            retry_of,
            state: State::Queued,
        },
        request,
        result: None,
    };
    job.verify()?;
    Ok(json!({"job": job}))
}
