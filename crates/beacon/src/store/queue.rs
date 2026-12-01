use anyhow::{Context, Result, ensure};
use beacon_core::queue::{Entry, Job, Output, Request, State};
use chrono::{DateTime, Utc};
use redb::{
    ReadTransaction, ReadableDatabase, ReadableTable, ReadableTableMetadata, TableDefinition,
    TableError, WriteTransaction,
};

use super::Store;

const ENTRIES: TableDefinition<u64, &[u8]> = TableDefinition::new("jobs_v1");
const REQUESTS: TableDefinition<u64, &[u8]> = TableDefinition::new("job_requests_v1");
const RESULTS: TableDefinition<u64, &[u8]> = TableDefinition::new("job_results_v1");
const KEYS: TableDefinition<&str, u64> = TableDefinition::new("job_keys_v1");

pub(crate) enum Finish {
    Completed(Output),
    Failed(String),
    Interrupted,
}

pub(super) fn prepare(txn: &WriteTransaction) -> Result<()> {
    txn.open_table(ENTRIES)?;
    txn.open_table(REQUESTS)?;
    txn.open_table(RESULTS)?;
    txn.open_table(KEYS)?;
    Ok(())
}

pub(super) fn restore(txn: &WriteTransaction, jobs: &[Job]) -> Result<()> {
    let mut entries = txn.open_table(ENTRIES)?;
    let mut requests = txn.open_table(REQUESTS)?;
    let mut results = txn.open_table(RESULTS)?;
    let mut keys = txn.open_table(KEYS)?;
    ensure!(
        entries.is_empty()? && requests.is_empty()? && results.is_empty()? && keys.is_empty()?,
        "Restore requires an empty job queue."
    );
    for job in jobs {
        let id = job.entry.id;
        entries.insert(id, serde_json::to_vec(&job.entry)?.as_slice())?;
        requests.insert(id, serde_json::to_vec(&job.request)?.as_slice())?;
        keys.insert(job.entry.idempotency_key.as_str(), id)?;
        if let Some(result) = &job.result {
            results.insert(id, serde_json::to_vec(result)?.as_slice())?;
        }
    }
    Ok(())
}

pub(super) fn archive_all(txn: &ReadTransaction) -> Result<Vec<Job>> {
    let entries = match txn.open_table(ENTRIES) {
        Ok(table) => table,
        Err(TableError::TableDoesNotExist(_)) => return Ok(Vec::new()),
        Err(error) => return Err(error.into()),
    };
    let requests = txn.open_table(REQUESTS)?;
    let results = txn.open_table(RESULTS)?;
    let keys = txn.open_table(KEYS)?;
    ensure!(
        entries.len()? == requests.len()? && entries.len()? == keys.len()?,
        "The job queue and its stored request index disagree."
    );
    let mut jobs = Vec::new();
    for stored in entries.iter()? {
        let (id, bytes) = stored?;
        let id = id.value();
        let entry = decode_entry(id, bytes.value())?;
        ensure!(
            keys.get(entry.idempotency_key.as_str())?
                .map(|row| row.value())
                == Some(id),
            "A job has an inconsistent idempotency key."
        );
        let request = read_request(&requests, id)?;
        let result = results
            .get(id)?
            .map(|value| serde_json::from_slice(value.value()))
            .transpose()?;
        jobs.push(Job {
            entry,
            request,
            result,
        });
    }
    ensure!(
        results.len()? == jobs.iter().filter(|job| job.result.is_some()).count() as u64,
        "The job queue has an unreferenced result."
    );
    Ok(jobs)
}

impl Store {
    pub(crate) fn submit_job(&self, request: &Request, key: Option<&str>) -> Result<Entry> {
        request.verify()?;
        let digest = request.sha256()?;
        let key = if let Some(key) = key {
            ensure!(
                (1..=200).contains(&key.len())
                    && key.trim() == key
                    && !key.chars().any(char::is_control),
                "An idempotency key must contain 1–200 bytes of single-line text."
            );
            format!("user:{key}")
        } else {
            format!("request:{digest}")
        };
        self.insert_job(request, key, digest, None)
    }

    pub(crate) fn retry_job(&self, id: u64) -> Result<Entry> {
        let read = self.0.begin_read()?;
        let previous = read_entry(&read.open_table(ENTRIES)?, id)?;
        ensure!(
            previous.state.can_retry(),
            "Only failed, canceled or interrupted jobs can be retried."
        );
        let request = read_request(&read.open_table(REQUESTS)?, id)?;
        drop(read);
        self.insert_job(
            &request,
            format!("retry:{id}"),
            previous.request_sha256,
            Some(id),
        )
    }

    fn insert_job(
        &self,
        request: &Request,
        key: String,
        digest: String,
        retry_of: Option<u64>,
    ) -> Result<Entry> {
        let txn = self.0.begin_write()?;
        let entry;
        {
            let mut entries = txn.open_table(ENTRIES)?;
            let mut keys = txn.open_table(KEYS)?;
            if let Some(existing) = keys.get(key.as_str())? {
                let recorded = read_entry(&entries, existing.value())?;
                ensure!(
                    recorded.idempotency_key == key && recorded.request_sha256 == digest,
                    "This idempotency key already belongs to different job inputs."
                );
                return Ok(recorded);
            }
            let last = entries.last()?.map_or(0, |(id, _)| id.value());
            let id = last.checked_add(1).context("Job IDs are exhausted.")?;
            let (title, cutoff, scenario_method) = request.description();
            entry = Entry {
                id,
                idempotency_key: key,
                request_sha256: digest,
                dataset_title: title.to_owned(),
                cutoff,
                created_at: Utc::now(),
                retry_of,
                state: State::Queued,
                scenario_method,
            };
            txn.open_table(REQUESTS)?
                .insert(id, serde_json::to_vec(request)?.as_slice())?;
            entries.insert(id, serde_json::to_vec(&entry)?.as_slice())?;
            keys.insert(entry.idempotency_key.as_str(), id)?;
        }
        txn.commit()?;
        Ok(entry)
    }

    pub(crate) fn job_entries(&self) -> Result<Vec<Entry>> {
        let txn = self.0.begin_read()?;
        txn.open_table(ENTRIES)?
            .iter()?
            .rev()
            .map(|row| {
                let (id, body) = row?;
                decode_entry(id.value(), body.value())
            })
            .collect()
    }

    pub(crate) fn is_job_current(&self, id: u64, started_at: DateTime<Utc>) -> Result<bool> {
        let txn = self.0.begin_read()?;
        let record = read_entry(&txn.open_table(ENTRIES)?, id)?;
        Ok(is_current(&record.state, started_at))
    }

    pub(crate) fn recover_jobs(&self) -> Result<()> {
        let txn = self.0.begin_write()?;
        {
            let mut entries = txn.open_table(ENTRIES)?;
            let mut interrupted = Vec::new();
            for row in entries.iter()? {
                let (id, bytes) = row?;
                let mut entry = decode_entry(id.value(), bytes.value())?;
                if let State::Running { started_at } = entry.state {
                    entry.state = State::Interrupted {
                        started_at,
                        finished_at: Utc::now().max(started_at),
                    };
                    interrupted.push(entry);
                }
            }
            for entry in interrupted {
                entries.insert(entry.id, serde_json::to_vec(&entry)?.as_slice())?;
            }
        }
        txn.commit()?;
        Ok(())
    }

    pub(crate) fn claim_job(&self) -> Result<Option<(Entry, Request)>> {
        let txn = self.0.begin_write()?;
        let claim;
        {
            let mut entries = txn.open_table(ENTRIES)?;
            let next = first_queued(&entries)?;
            let Some(mut entry) = next else {
                return Ok(None);
            };
            let request = read_request(&txn.open_table(REQUESTS)?, entry.id)?;
            request.verify()?;
            ensure!(
                request.sha256()? == entry.request_sha256,
                "The queued inputs no longer match their digest."
            );
            entry.state = State::Running {
                started_at: Utc::now().max(entry.created_at),
            };
            entries.insert(entry.id, serde_json::to_vec(&entry)?.as_slice())?;
            claim = (entry, request);
        }
        txn.commit()?;
        Ok(Some(claim))
    }

    pub(crate) fn cancel_job(&self, id: u64) -> Result<Entry> {
        let txn = self.0.begin_write()?;
        let mut entry;
        {
            let mut jobs = txn.open_table(ENTRIES)?;
            entry = read_entry(&jobs, id)?;
            if matches!(entry.state, State::Canceled { .. }) {
                return Ok(entry);
            }
            ensure!(
                matches!(entry.state, State::Queued | State::Running { .. }),
                "This job has already finished."
            );
            let started_at = entry.state.started_at();
            entry.state = State::Canceled {
                started_at,
                finished_at: Utc::now().max(started_at.unwrap_or(entry.created_at)),
            };
            jobs.insert(id, serde_json::to_vec(&entry)?.as_slice())?;
        }
        txn.commit()?;
        Ok(entry)
    }

    pub(crate) fn finish_job(
        &self,
        id: u64,
        started_at: DateTime<Utc>,
        output: Finish,
    ) -> Result<Entry> {
        let txn = self.0.begin_write()?;
        let mut entry;
        {
            let mut jobs = txn.open_table(ENTRIES)?;
            entry = read_entry(&jobs, id)?;
            if !is_current(&entry.state, started_at) {
                return Ok(entry);
            }
            let finished_at = Utc::now().max(started_at);
            entry.state = match output {
                Finish::Completed(result) => {
                    let request = read_request(&txn.open_table(REQUESTS)?, id)?;
                    result.verify_for(&request)?;
                    let body = serde_json::to_vec(&result)?;
                    let result_sha256 = beacon_core::sha256(&body);
                    txn.open_table(RESULTS)?.insert(id, body.as_slice())?;
                    State::Completed {
                        started_at,
                        finished_at,
                        result_sha256,
                    }
                }
                Finish::Failed(message) => State::Failed {
                    started_at,
                    finished_at,
                    message,
                },
                Finish::Interrupted => State::Interrupted {
                    started_at,
                    finished_at,
                },
            };
            jobs.insert(id, serde_json::to_vec(&entry)?.as_slice())?;
        }
        txn.commit()?;
        Ok(entry)
    }

    pub(crate) fn completed_job(&self, id: u64) -> Result<Job> {
        let txn = self.0.begin_read()?;
        let entry = read_entry(&txn.open_table(ENTRIES)?, id)?;
        if !matches!(entry.state, State::Completed { .. }) {
            anyhow::bail!(
                "No result is available for this {} job.",
                entry.state.label().to_lowercase()
            );
        }
        let request = read_request(&txn.open_table(REQUESTS)?, id)?;
        let result = {
            let results = txn.open_table(RESULTS)?;
            let stored = results
                .get(id)?
                .context("The completed job has no stored result.")?;
            serde_json::from_slice(stored.value())?
        };
        Ok(Job {
            entry,
            request,
            result: Some(result),
        })
    }
}

fn decode_entry(id: u64, bytes: &[u8]) -> Result<Entry> {
    let entry: Entry = serde_json::from_slice(bytes)?;
    ensure!(entry.id == id, "A job disagrees with its stored ID.");
    Ok(entry)
}

fn read_entry(table: &impl ReadableTable<u64, &'static [u8]>, id: u64) -> Result<Entry> {
    let body = table.get(id)?.context("Unknown job.")?;
    decode_entry(id, body.value())
}

fn read_request(table: &impl ReadableTable<u64, &'static [u8]>, id: u64) -> Result<Request> {
    let stored = table.get(id)?.context("The job has no saved inputs.")?;
    Ok(serde_json::from_slice(stored.value())?)
}

fn first_queued(table: &impl ReadableTable<u64, &'static [u8]>) -> Result<Option<Entry>> {
    for row in table.iter()? {
        let (id, body) = row?;
        let entry = decode_entry(id.value(), body.value())?;
        if matches!(entry.state, State::Queued) {
            return Ok(Some(entry));
        }
    }
    Ok(None)
}

fn is_current(state: &State, started_at: DateTime<Utc>) -> bool {
    matches!(state, State::Running { started_at: running_at } if *running_at == started_at)
}
