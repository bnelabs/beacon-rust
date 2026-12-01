mod process;

use std::fs::{self, File};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use beacon_core::queue::{Entry, Output, Replayed, Request, State};
use beacon_core::{Assumptions, Error, Run};
use rustix::fs::{FlockOperation, Mode, OFlags, flock};

use crate::store::{JobFinish, Store};
use crate::workflow::{Selection, preview};

pub(crate) use process::serve as serve_scenario;

pub(crate) fn submit(
    db: &Path,
    selection: &Selection,
    cutoff: &str,
    assumptions: Assumptions,
    key: Option<&str>,
) -> Result<Entry> {
    let inputs = preview(db, selection, cutoff)?.inputs;
    let request = Request::new(inputs, assumptions)?;
    with_store(db, |store| store.submit_job(&request, key))
}

pub(crate) fn list(db: &Path) -> Result<Vec<Entry>> {
    with_store(db, |store| {
        let entries = store.job_entries()?;
        if entries
            .iter()
            .any(|entry| matches!(entry.state, State::Running { .. }))
            && let Some(_lease) = try_worker_lease(db)?
        {
            store.recover_jobs()?;
            return store.job_entries();
        }
        Ok(entries)
    })
}

pub(crate) fn submit_scenario(
    db: &Path,
    case: beacon_core::scenario::Case,
    key: Option<&str>,
) -> Result<Entry> {
    let request = Request::scenario(case)?;
    with_store(db, |store| store.submit_job(&request, key))
}

pub(crate) fn result(db: &Path, id: u64) -> Result<Replayed> {
    Ok(with_store(db, |store| store.completed_job(id))?.replay()?)
}

pub(crate) fn drain(
    db: &Path,
    stop: &AtomicBool,
    mut notify: impl FnMut(Entry),
) -> Result<Vec<Entry>> {
    with_store(db, |_| Ok(()))?;
    let _lease = try_worker_lease(db)?.context("Another worker is processing this workspace.")?;
    with_store(db, Store::recover_jobs)?;
    while !stop.load(Ordering::Relaxed) {
        let Some((entry, request)) = with_store(db, Store::claim_job)? else {
            break;
        };
        notify(entry.clone());
        let started_at = entry
            .state
            .started_at()
            .context("The claimed job has no start time.")?;
        let mut next_poll = Instant::now();
        let checkpoint = || {
            if stop.load(Ordering::Relaxed) {
                return Err(Error::Stopped);
            }
            let now = Instant::now();
            if now >= next_poll {
                next_poll = now + Duration::from_millis(50);
                let active = with_store(db, |store| store.is_job_current(entry.id, started_at))
                    .map_err(|error| Error::Invalid(format!("Read job status: {error:#}")))?;
                if !active {
                    return Err(Error::Stopped);
                }
            }
            Ok(())
        };
        let outcome = match request {
            Request::Clearing(request) => {
                Run::with_checkpoints(request.inputs, request.assumptions, checkpoint)
                    .map(|run| Output::Clearing(Box::new(run)))
                    .map_err(Into::into)
            }
            request @ Request::Scenario(_) => process::calculate(request, checkpoint),
        };
        let result = match outcome {
            Ok(report) if !stop.load(Ordering::Relaxed) => JobFinish::Completed(report),
            Ok(_) => JobFinish::Interrupted,
            Err(error) if matches!(error.downcast_ref::<Error>(), Some(Error::Stopped)) => {
                JobFinish::Interrupted
            }
            Err(error) => JobFinish::Failed(error.to_string()),
        };
        notify(with_store(db, |store| {
            store.finish_job(entry.id, started_at, result)
        })?);
    }
    with_store(db, Store::job_entries)
}

pub(crate) fn with_store<T>(db: &Path, use_store: impl FnOnce(&Store) -> Result<T>) -> Result<T> {
    use_store(&Store::open(db)?)
}

fn try_worker_lease(db: &Path) -> Result<Option<File>> {
    let canonical = fs::canonicalize(db).context("Locate the canonical workspace file.")?;
    let mut lock_path = canonical.into_os_string();
    lock_path.push(".beacon-worker");
    let descriptor = rustix::fs::open(
        Path::new(&lock_path),
        OFlags::RDWR | OFlags::CREATE | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::RUSR | Mode::WUSR,
    )
    .context("Open the workspace worker lock.")?;
    match flock(&descriptor, FlockOperation::NonBlockingLockExclusive) {
        Ok(()) => Ok(Some(File::from(descriptor))),
        Err(rustix::io::Errno::WOULDBLOCK) => Ok(None),
        Err(error) => Err(error).context("Acquire the workspace worker lock."),
    }
}

#[cfg(test)]
mod tests {
    use beacon_core::EXAMPLE_BEFORE;

    use super::*;

    fn submit_example(db: &Path) -> Entry {
        submit(
            db,
            &Selection::Example,
            EXAMPLE_BEFORE,
            Assumptions::default(),
            None,
        )
        .unwrap()
    }

    #[test]
    fn restart_preserves_inputs_and_recovers_only_abandoned_jobs() {
        let directory = tempfile::tempdir().unwrap();
        let db = directory.path().join("workspace.redb");
        let first = submit_example(&db);
        assert_eq!(submit_example(&db).id, first.id);
        let lease = try_worker_lease(&db).unwrap().unwrap();
        assert!(try_worker_lease(&db).unwrap().is_none());
        let (running, _) = with_store(&db, Store::claim_job).unwrap().unwrap();
        assert_eq!(running.id, first.id);
        assert!(matches!(list(&db).unwrap()[0].state, State::Running { .. }));
        drop(lease);

        assert!(matches!(
            list(&db).unwrap()[0].state,
            State::Interrupted { .. }
        ));
        let retry = with_store(&db, |store| store.retry_job(first.id)).unwrap();
        assert_eq!(retry.retry_of, Some(first.id));
        assert_eq!(retry.request_sha256, first.request_sha256);
        assert_eq!(
            with_store(&db, |store| store.retry_job(first.id))
                .unwrap()
                .id,
            retry.id
        );
        let finished = drain(&db, &AtomicBool::new(false), |_| {}).unwrap();
        assert!(matches!(finished[0].state, State::Completed { .. }));
        let Replayed::Clearing(run) = result(&db, retry.id).unwrap() else {
            panic!("Expected clearing")
        };
        assert_eq!(run.result.total_shortfall, 14.0);
        run.replay().unwrap();
    }

    #[test]
    fn running_cancellation_fences_a_late_success() {
        let directory = tempfile::tempdir().unwrap();
        let db = directory.path().join("workspace.redb");
        let submitted = submit_example(&db);
        let _lease = try_worker_lease(&db).unwrap().unwrap();
        let (running, request) = with_store(&db, Store::claim_job).unwrap().unwrap();
        let started_at = running.state.started_at().unwrap();
        let canceled = with_store(&db, |store| store.cancel_job(submitted.id)).unwrap();
        assert!(matches!(canceled.state, State::Canceled { .. }));
        let output = request.calculate().unwrap();
        let settled = with_store(&db, |store| {
            store.finish_job(submitted.id, started_at, JobFinish::Completed(output))
        })
        .unwrap();
        assert!(matches!(settled.state, State::Canceled { .. }));
        assert!(result(&db, submitted.id).is_err());
    }
}
