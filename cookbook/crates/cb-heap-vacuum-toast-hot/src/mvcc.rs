//! Transaction status (the commit log) and snapshots.

use std::collections::{BTreeMap, BTreeSet};

pub type Xid = u64;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum XStatus {
    InProgress,
    Committed,
    Aborted,
}

#[derive(Default)]
pub struct Clog {
    status: BTreeMap<Xid, XStatus>,
    pub next: Xid,
}

impl Clog {
    pub fn new() -> Clog {
        Clog { status: BTreeMap::new(), next: 1 }
    }
    pub fn begin(&mut self) -> Xid {
        let x = self.next;
        self.next += 1;
        self.status.insert(x, XStatus::InProgress);
        x
    }
    pub fn finish(&mut self, x: Xid, s: XStatus) {
        self.status.insert(x, s);
    }
    /// A transaction id the log no longer knows is treated as aborted. That is the wraparound disaster: once the log is
    /// truncated, a tuple whose creator is forgotten vanishes unless VACUUM froze it first.
    pub fn status(&self, x: Xid) -> XStatus {
        self.status.get(&x).copied().unwrap_or(XStatus::Aborted)
    }
    pub fn active(&self) -> BTreeSet<Xid> {
        self.status.iter().filter(|(_, s)| **s == XStatus::InProgress).map(|(x, _)| *x).collect()
    }
    /// Forget the status of every transaction below `before` (what Postgres does to pg_xact after freezing).
    pub fn truncate(&mut self, before: Xid) {
        self.status.retain(|x, _| *x >= before);
    }
}

/// What a statement may see: the transactions committed before it started, and its own changes.
#[derive(Clone, Debug)]
pub struct Snapshot {
    pub me: Xid,
    /// Ids at or above this had not started.
    pub xmax: Xid,
    pub active: BTreeSet<Xid>,
    /// The oldest transaction this snapshot might still care about.
    pub xmin: Xid,
}
