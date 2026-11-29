//! The domain: what a client asks for (`Spec`, validated all at once), a job's status and event log, and the
//! `Store` that holds the jobs, the idempotency keys, a logical clock and the closed flag. Creating a job, or
//! finding the one a key already made, is one step under one lock.

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::sync::watch;

use crate::errors::ApiError;

fn default_format() -> String {
    "png".into()
}
fn default_work_ms() -> u64 {
    20
}

/// What the client asked for. `work_ms` simulates how long the resize takes.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Spec {
    pub(crate) source: String,
    pub(crate) width: u32,
    pub(crate) height: u32,
    #[serde(default = "default_format")]
    pub(crate) format: String,
    #[serde(default = "default_work_ms")]
    pub(crate) work_ms: u64,
}

impl Spec {
    /// Collect ALL problems so the client can fix them in one round trip.
    pub(crate) fn validate(&self) -> Result<(), Vec<String>> {
        let mut problems = vec![];
        if self.source.trim().is_empty() {
            problems.push("source must not be empty".to_string());
        }
        for (name, v) in [("width", self.width), ("height", self.height)] {
            if !(1..=8192).contains(&v) {
                problems.push(format!("{name} must be between 1 and 8192, got {v}"));
            }
        }
        if !["png", "jpg", "webp"].contains(&self.format.as_str()) {
            problems.push(format!(
                "format must be png, jpg or webp, got {}",
                self.format
            ));
        }
        if self.work_ms > 10_000 {
            problems.push("work_ms must be at most 10000".to_string());
        }
        if problems.is_empty() {
            Ok(())
        } else {
            Err(problems)
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Status {
    Queued,
    Running,
    Succeeded,
    Failed,
    Cancelled,
}

impl Status {
    pub(crate) fn is_terminal(self) -> bool {
        matches!(self, Self::Succeeded | Self::Failed | Self::Cancelled)
    }
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Queued => "queued",
            Self::Running => "running",
            Self::Succeeded => "succeeded",
            Self::Failed => "failed",
            Self::Cancelled => "cancelled",
        }
    }
}

pub(crate) struct LogEvent {
    pub(crate) id: u64,
    pub(crate) name: &'static str,
    pub(crate) data: String,
}

pub(crate) struct Job {
    pub(crate) id: u64,
    pub(crate) spec: Spec,
    pub(crate) status: Status,
    created_at: u64,
    updated_at: u64,
    pub(crate) output: Option<String>,
    pub(crate) error: Option<String>,
    pub(crate) events: Vec<LogEvent>,
    pub(crate) cancel: watch::Sender<bool>,
    /// The work future holds a clone while it is alive.
    pub(crate) work_alive: Arc<()>,
    /// Set if the job became final while its work future still existed. It must stay false.
    pub(crate) outlived_by_work: bool,
}

impl Job {
    /// Every transition goes through here, so status, timestamp and event log can never disagree.
    pub(crate) fn record(&mut self, status: Status, name: &'static str, now: u64) {
        self.status = status;
        self.updated_at = now;
        let id = self.events.len() as u64 + 1; // ids are per job and strictly increasing
        let data = json!({"job_id": self.id, "status": status.label()}).to_string();
        self.events.push(LogEvent { id, name, data });
    }

    pub(crate) fn view(&self) -> Value {
        json!({
            "id": self.id, "status": self.status, "source": self.spec.source,
            "width": self.spec.width, "height": self.spec.height, "format": self.spec.format,
            "created_at": self.created_at, "updated_at": self.updated_at,
            "output": self.output, "error": self.error,
        })
    }
}

#[derive(Default)]
pub(crate) struct Store {
    pub(crate) jobs: BTreeMap<u64, Job>, // BTreeMap: iteration order == id order, which makes pagination stable
    keys: HashMap<String, u64>,          // Idempotency-Key -> job id
    next_id: u64,
    pub(crate) clock: u64, // in the store, so time order is the order in which changes were made
    pub(crate) closed: bool, // in the store, so closing and creating cannot overlap
}

impl Store {
    pub(crate) fn tick(&mut self) -> u64 {
        self.clock += 1;
        self.clock
    }

    /// Create the job, or return the one this key already made. The `bool` says whether it is new.
    /// `&mut self` means the caller holds the lock: the key look-up, the closed check and the insert are one step.
    /// `admitted` runs right after a new job has passed the closed check.
    pub(crate) fn submit(
        &mut self,
        key: &str,
        spec: Spec,
        admitted: impl FnOnce(),
    ) -> Result<(u64, bool), ApiError> {
        // The retry check comes first: a client retrying an accepted job gets it back, even during shutdown.
        if let Some(id) = self.keys.get(key).copied() {
            return if self.jobs[&id].spec == spec {
                Ok((id, false))
            } else {
                Err(ApiError::KeyReuse)
            };
        }
        if self.closed {
            return Err(ApiError::ShuttingDown);
        }
        admitted();
        self.next_id += 1;
        let id = self.next_id;
        let now = self.tick();
        let mut job = Job {
            id,
            spec,
            status: Status::Queued,
            created_at: now,
            updated_at: now,
            output: None,
            error: None,
            events: vec![],
            cancel: watch::Sender::new(false),
            work_alive: Arc::new(()),
            outlived_by_work: false,
        };
        job.record(Status::Queued, "job.queued", now);
        self.jobs.insert(id, job);
        self.keys.insert(key.to_string(), id);
        Ok((id, true))
    }
}

#[derive(Debug, PartialEq)]
pub(crate) struct ShutdownReport {
    pub(crate) total: usize,
    pub(crate) succeeded: usize,
    pub(crate) failed: usize,
    pub(crate) cancelled: usize,
    pub(crate) unfinished: usize,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spec(source: &str) -> Spec {
        serde_json::from_value(json!({"source": source, "width": 10, "height": 10})).unwrap()
    }

    #[test]
    fn defaults_fill_in_and_unknown_fields_are_refused() {
        let s = spec("a.png");
        assert_eq!((s.format.as_str(), s.work_ms), ("png", 20));
        let extra = json!({"source": "a", "width": 1, "height": 1, "colour": "red"});
        assert!(serde_json::from_value::<Spec>(extra).is_err());
    }

    #[test]
    fn validation_reports_every_problem_at_once() {
        let bad = Spec {
            source: " ".into(),
            width: 0,
            height: 9000,
            format: "gif".into(),
            work_ms: 20_000,
        };
        assert_eq!(bad.validate().unwrap_err().len(), 5);
        assert_eq!(spec("a.png").validate(), Ok(()));
    }

    #[test]
    fn a_key_gives_back_its_job_refuses_another_spec_and_a_closed_store_takes_no_new_key() {
        let mut store = Store::default();
        assert_eq!(store.submit("k", spec("a.png"), || {}).unwrap(), (1, true));
        assert_eq!(store.submit("k", spec("a.png"), || {}).unwrap(), (1, false));
        assert!(matches!(
            store.submit("k", spec("b.png"), || {}),
            Err(ApiError::KeyReuse)
        ));
        store.closed = true;
        assert!(matches!(
            store.submit("new", spec("a.png"), || {}),
            Err(ApiError::ShuttingDown)
        ));
        assert_eq!(
            store.submit("k", spec("a.png"), || {}).unwrap(),
            (1, false),
            "a retry still works"
        );
    }

    #[test]
    fn every_transition_appends_an_event_with_the_next_id() {
        let mut store = Store::default();
        store.submit("k", spec("a.png"), || {}).unwrap();
        let now = store.tick();
        let job = store.jobs.get_mut(&1).unwrap();
        job.record(Status::Running, "job.started", now);
        let ids: Vec<(u64, &str)> = job.events.iter().map(|e| (e.id, e.name)).collect();
        assert_eq!(ids, vec![(1, "job.queued"), (2, "job.started")]);
        assert_eq!((job.created_at, job.updated_at), (1, 2));
        assert_eq!(job.view()["status"], "running");
    }
}
