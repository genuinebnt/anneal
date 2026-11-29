//! The shared state and the workers. `App` is cheap to clone (`Arc<Inner>`). Each job gets one tokio task: it waits
//! for a permit (or for cancellation), runs the resize in a CHILD task so a panic becomes `failed`, and `select!`s
//! on a `watch` channel for cancellation. `shutdown` closes the store and waits on a counter, so it is
//! cancel-safe.

use std::sync::atomic::AtomicUsize;
use std::sync::atomic::Ordering::SeqCst;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::Duration;

use serde_json::Value;
use tokio::sync::{OwnedSemaphorePermit, Semaphore, watch};

use crate::domain::{ShutdownReport, Spec, Status, Store};
use crate::errors::ApiError;

pub(crate) struct Inner {
    pub(crate) store: Mutex<Store>,
    pub(crate) permits: Arc<Semaphore>,
    unfinished: watch::Sender<usize>, // jobs not yet final; changed only while the store is locked
    pub(crate) on_admit: OnceLock<Box<dyn Fn() + Send + Sync>>, // only the edge checks set it, to pause a submit
    pub(crate) in_flight: AtomicUsize,
    pub(crate) max_in_flight: AtomicUsize,
}

#[derive(Clone)]
pub(crate) struct App {
    pub(crate) inner: Arc<Inner>,
}

/// RAII marker for "a job is executing now"; the decrement also happens if the task is dropped.
struct FlightGuard(Arc<Inner>);

impl Drop for FlightGuard {
    fn drop(&mut self) {
        self.0.in_flight.fetch_sub(1, SeqCst);
    }
}

/// What a running job occupies. `finish` frees it in the same step that makes the job final.
pub(crate) struct Slot {
    _flight: FlightGuard,
    _permit: OwnedSemaphorePermit,
}

impl App {
    pub(crate) fn new(max_concurrent: usize) -> Self {
        assert!(max_concurrent > 0, "with no slot, no job could ever run");
        let inner = Inner {
            store: Mutex::default(),
            permits: Arc::new(Semaphore::new(max_concurrent)),
            unfinished: watch::Sender::new(0),
            on_admit: OnceLock::new(),
            in_flight: AtomicUsize::new(0),
            max_in_flight: AtomicUsize::new(0),
        };
        App {
            inner: Arc::new(inner),
        }
    }

    /// A poisoned lock only means some thread panicked while holding it; no change is left half done by a panic we
    /// expect, so keep going.
    pub(crate) fn store(&self) -> MutexGuard<'_, Store> {
        self.inner.store.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Create the job (or return the one this key already made) and start its worker.
    /// Everything is decided under one lock: two racing retries cannot both create a job, and no job can appear
    /// after `shutdown` has found nothing left to wait for.
    pub(crate) fn submit(&self, key: &str, spec: Spec) -> Result<(Value, bool), ApiError> {
        let mut store = self.store();
        let (id, created) = store.submit(key, spec, || {
            if let Some(hook) = self.inner.on_admit.get() {
                hook();
            }
        })?;
        let job = &store.jobs[&id];
        let view = job.view();
        let cancel = job.cancel.subscribe();
        if created {
            self.inner.unfinished.send_modify(|n| *n += 1);
        }
        drop(store);
        if created {
            // Nobody owns the handle: the counter is how `shutdown` waits, so nothing it does can abort a worker.
            tokio::spawn(run_job(self.clone(), id, cancel));
        }
        Ok((view, created))
    }

    /// Queued to running, plus a token for the work future. `None` once a cancel has been accepted: the check and
    /// the change happen under the lock that `cancel_job` holds, so no cancel can slip in between.
    pub(crate) fn mark_running(&self, id: u64) -> Option<(Spec, Arc<()>)> {
        let mut store = self.store();
        let job = &store.jobs[&id];
        if job.status != Status::Queued || *job.cancel.borrow() {
            return None; // a refusal changes nothing, the clock included
        }
        let now = store.tick();
        let job = store.jobs.get_mut(&id).expect("job exists");
        job.record(Status::Running, "job.started", now);
        Some((job.spec.clone(), job.work_alive.clone()))
    }

    /// Make the job final, once. An accepted cancel wins, even over work that finished before the worker saw it.
    pub(crate) fn finish(&self, id: u64, outcome: Result<String, String>, slot: Option<Slot>) {
        let mut store = self.store();
        if store.jobs[&id].status.is_terminal() {
            return;
        }
        let now = store.tick();
        let job = store.jobs.get_mut(&id).expect("job exists");
        let (status, name) = if *job.cancel.borrow() {
            (Status::Cancelled, "job.cancelled")
        } else {
            match outcome {
                Ok(output) => {
                    job.output = Some(output);
                    (Status::Succeeded, "job.succeeded")
                }
                Err(error) => {
                    job.error = Some(error);
                    (Status::Failed, "job.failed")
                }
            }
        };
        job.outlived_by_work = Arc::strong_count(&job.work_alive) > 1;
        job.record(status, name, now);
        drop(slot); // still locked: nobody can see a final job that holds a slot
        self.inner.unfinished.send_modify(|n| *n -= 1);
    }

    fn enter_flight(&self) -> FlightGuard {
        let now = self.inner.in_flight.fetch_add(1, SeqCst) + 1;
        self.inner.max_in_flight.fetch_max(now, SeqCst);
        FlightGuard(self.inner.clone())
    }

    /// Stop accepting new jobs, wait until every accepted job is final (queued and running), then count outcomes.
    /// Cancel-safe: giving up on this future stops no job (the service stays closed), and it may be called again.
    pub(crate) async fn shutdown(&self) -> ShutdownReport {
        self.store().closed = true;
        let mut unfinished = self.inner.unfinished.subscribe();
        let _ = unfinished.wait_for(|n| *n == 0).await; // the sender lives in `self`, so this cannot fail
        let store = self.store();
        let count = |s: Status| store.jobs.values().filter(|j| j.status == s).count();
        let unfinished = store
            .jobs
            .values()
            .filter(|j| !j.status.is_terminal())
            .count();
        ShutdownReport {
            total: store.jobs.len(),
            succeeded: count(Status::Succeeded),
            failed: count(Status::Failed),
            cancelled: count(Status::Cancelled),
            unfinished,
        }
    }
}

/// Resolves when cancellation was requested. `let _` drops the watch guard immediately (never held across an await).
async fn cancelled(rx: &mut watch::Receiver<bool>) {
    let _ = rx.wait_for(|c| *c).await;
}

async fn run_job(app: App, id: u64, mut cancel: watch::Receiver<bool>) {
    // Waiting for a permit is cancellable too. `biased` looks at the cancel first.
    let permit = tokio::select! {
        biased;
        _ = cancelled(&mut cancel) => None,
        p = app.inner.permits.clone().acquire_owned() => Some(p.expect("semaphore is never closed")),
    };
    let Some(permit) = permit else {
        app.finish(id, Err("cancelled".into()), None); // the accepted cancel decides the status
        return;
    };
    // A cancel may have arrived since the select; `mark_running` has the last word.
    let Some((spec, alive)) = app.mark_running(id) else {
        app.finish(id, Err("cancelled".into()), None);
        return;
    };
    let slot = Slot {
        _flight: app.enter_flight(),
        _permit: permit,
    };
    tracing::info!(job = id, source = %spec.source, "job started");
    // The resize runs in a CHILD task: if it panics, only the child dies and we see a JoinError here.
    let mut work = tokio::spawn(async move {
        let _alive = alive;
        resize(spec).await
    });
    let joined = tokio::select! {
        biased;
        _ = cancelled(&mut cancel) => {
            work.abort(); // cooperative: stops at the child's next .await point...
            (&mut work).await // ...so wait until it really is gone before reporting and freeing the slot
        }
        joined = &mut work => joined,
    };
    let outcome = joined.unwrap_or_else(|e| Err(format!("worker panicked: {}", panic_message(e))));
    app.finish(id, outcome, Some(slot));
    tracing::info!(job = id, "job finished");
}

fn panic_message(e: tokio::task::JoinError) -> String {
    match e.try_into_panic() {
        Ok(p) => p
            .downcast_ref::<String>()
            .cloned()
            .or_else(|| p.downcast_ref::<&str>().map(|s| s.to_string()))
            .unwrap_or_else(|| "unknown panic".into()),
        Err(e) => e.to_string(), // not a panic: the task was aborted
    }
}

/// The "image work". Magic source names let tests trigger failures deterministically.
async fn resize(spec: Spec) -> Result<String, String> {
    tokio::time::sleep(Duration::from_millis(spec.work_ms)).await;
    if spec.source.starts_with("panic") {
        panic!("decoder crashed on {}", spec.source);
    }
    if spec.source.ends_with(".corrupt") {
        return Err(format!("{} is not a valid image", spec.source));
    }
    Ok(format!(
        "{}_{}x{}.{}",
        spec.source, spec.width, spec.height, spec.format
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spec(source: &str) -> Spec {
        serde_json::from_value(
            serde_json::json!({"source": source, "width": 4, "height": 3, "work_ms": 0}),
        )
        .unwrap()
    }

    #[tokio::test]
    async fn the_resize_names_its_output_and_fails_on_a_corrupt_source() {
        assert_eq!(resize(spec("cat.png")).await, Ok("cat.png_4x3.png".into()));
        assert!(
            resize(spec("x.corrupt"))
                .await
                .unwrap_err()
                .contains("not a valid image")
        );
    }

    #[tokio::test]
    async fn a_panic_in_a_child_task_becomes_its_message() {
        let joined = tokio::spawn(async { panic!("boom {}", 7) }).await;
        assert_eq!(panic_message(joined.unwrap_err()), "boom 7");
    }

    #[tokio::test]
    async fn shutdown_waits_for_every_job_and_counts_the_outcomes() {
        let app = App::new(2);
        for (key, source) in [("a", "a.png"), ("b", "b.corrupt"), ("c", "c.png")] {
            assert!(app.submit(key, spec(source)).unwrap().1);
        }
        let report = app.shutdown().await;
        assert_eq!(
            report,
            ShutdownReport {
                total: 3,
                succeeded: 2,
                failed: 1,
                cancelled: 0,
                unfinished: 0
            }
        );
        assert_eq!(app.inner.permits.available_permits(), 2);
    }
}
