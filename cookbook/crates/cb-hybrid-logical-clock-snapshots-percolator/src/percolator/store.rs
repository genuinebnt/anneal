//! The store Percolator runs on. It offers only atomic SINGLE-ROW operations: each method of [`Store`] that touches one
//! row models one single-row transaction.
//!
//! A row has three columns: DATA[start_ts] = value, LOCK = {start_ts, primary, expiry} and WRITE[commit_ts] = a pointer
//! to a start_ts. The store also is the timestamp oracle. [`Store::resolve`] is lazy crash recovery: whoever meets a
//! stale lock asks the PRIMARY row what happened, and rolls back or forward.
//!
//! [`Bug`] switches on one of three injected protocol bugs, which the oracle must catch.

use std::cell::Cell;
use std::collections::BTreeMap;

use crate::{INITIAL, Key, Ts};

pub(crate) const TTL: u64 = 40; // lock time-to-live in scheduler ticks

/// A lock left by a prewrite: whose transaction (start_ts), which row is its primary, and when it expires.
#[derive(Clone, Debug)]
pub struct Lock {
    pub(crate) start: Ts,
    primary: Key,
    expires: u64,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum WriteRec {
    Put { start: Ts },
    Rollback { start: Ts },
}
/// One row. Every method of `Store` that touches a single row models one atomic single-row transaction.
#[derive(Default, Clone)]
pub(crate) struct Row {
    pub(crate) data: BTreeMap<Ts, i64>,
    pub(crate) lock: Option<Lock>,
    pub(crate) write: BTreeMap<Ts, WriteRec>, // keyed by commit_ts (a rollback record is keyed by its start_ts)
}

/// Which protocol bug, if any, the store and its clients run with.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Bug {
    /// The protocol as described.
    None,
    /// Recovery rolls a stale secondary back from its TTL alone, without asking the primary.
    IgnorePrimary,
    /// Prewrite forgets the write-write conflict check.
    NoConflictCheck,
    /// Commit of the primary does not check that our lock is still there.
    BlindPrimaryCommit,
}

#[derive(Default, Clone, Debug)]
pub(crate) struct PStats {
    pub(crate) started: u64,
    pub(crate) committed: u64,
    pub(crate) audits: u64,
    pub(crate) conflict_write: u64,
    pub(crate) conflict_lock: u64,
    pub(crate) read_blocked: u64,
    pub(crate) aborted_rolled_back: u64,
    pub(crate) rolled_back: u64,
    pub(crate) rolled_forward: u64,
    pub(crate) waits: u64,
}

/// The rows, the timestamp oracle, the scheduler's clock (`now`, in ticks) and the run's counters.
pub struct Store {
    pub(crate) rows: Vec<Row>,
    pub(crate) tso: Ts,
    pub(crate) now: u64,
    bug: Bug,
    pub(crate) st: PStats,
    /// A WRITE record that points at DATA which does not exist (only a broken protocol can produce one).
    pub(crate) dangling: Cell<Option<(Key, Ts)>>,
}

/// What [`Store::resolve`] did with a lock it was asked about.
pub(crate) enum Resolved {
    /// The lock is gone: rolled back, rolled forward, or already handled.
    Cleared,
    /// The owner may still be alive: wait.
    Alive,
}

impl Store {
    pub fn new(accounts: u32, bug: Bug) -> Store {
        let mut s = Store {
            rows: vec![Row::default(); accounts as usize],
            tso: 1,
            now: 0,
            bug,
            st: PStats::default(),
            dangling: Cell::new(None),
        };
        for r in &mut s.rows {
            r.data.insert(1, INITIAL);
            r.write.insert(2, WriteRec::Put { start: 1 });
        }
        s.tso = 2;
        s
    }
    pub fn timestamp(&mut self) -> Ts {
        self.tso += 1;
        self.tso
    }
    /// The newest committed value with commit_ts < ts.
    pub fn snapshot_value(&self, k: Key, ts: Ts) -> i64 {
        let row = &self.rows[k as usize];
        for (_, w) in row.write.range(..ts).rev() {
            if let WriteRec::Put { start } = w {
                return row.data.get(start).copied().unwrap_or_else(|| {
                    self.dangling.set(Some((k, *start))); // reported by the oracle
                    0
                });
            }
        }
        panic!("key {k} has no version before {ts}")
    }
    /// Snapshot read. `Err(lock)` means a lock that might hide an earlier commit is in the way.
    pub fn read(&self, k: Key, ts: Ts) -> Result<i64, Lock> {
        match &self.rows[k as usize].lock {
            Some(l) if l.start < ts => Err(l.clone()),
            _ => Ok(self.snapshot_value(k, ts)),
        }
    }
    pub fn prewrite(
        &mut self,
        k: Key,
        value: i64,
        start: Ts,
        primary: Key,
    ) -> Result<(), Option<Lock>> {
        let expires = self.now + TTL;
        let row = &mut self.rows[k as usize];
        if self.bug != Bug::NoConflictCheck && row.write.range(start..).next().is_some() {
            self.st.conflict_write += 1;
            return Err(None);
        }
        if let Some(l) = &row.lock {
            self.st.conflict_lock += 1;
            return Err(Some(l.clone()));
        }
        row.data.insert(start, value);
        row.lock = Some(Lock {
            start,
            primary,
            expires,
        });
        Ok(())
    }
    pub(crate) fn holds_lock(&self, k: Key, start: Ts) -> bool {
        self.rows[k as usize]
            .lock
            .as_ref()
            .is_some_and(|l| l.start == start)
    }
    /// Turn a lock into a WRITE record.
    fn commit_row(&mut self, k: Key, start: Ts, commit: Ts) {
        let row = &mut self.rows[k as usize];
        row.write.insert(commit, WriteRec::Put { start });
        if row.lock.as_ref().is_some_and(|l| l.start == start) {
            row.lock = None;
        }
    }
    /// THE commit point.
    pub fn commit_primary(&mut self, k: Key, start: Ts, commit: Ts) -> bool {
        if self.bug != Bug::BlindPrimaryCommit && !self.holds_lock(k, start) {
            return false; // somebody decided we were dead and rolled us back
        }
        self.commit_row(k, start, commit);
        true
    }
    pub fn commit_secondary(&mut self, k: Key, start: Ts, commit: Ts) {
        // if the lock is gone, a reader already rolled this row forward (the primary is committed, so it cannot be a rollback)
        if self.holds_lock(k, start) {
            self.commit_row(k, start, commit);
        }
    }
    pub(crate) fn rollback_row(&mut self, k: Key, start: Ts, leave_record: bool) {
        let row = &mut self.rows[k as usize];
        if row.lock.as_ref().is_some_and(|l| l.start == start) {
            row.lock = None;
            row.data.remove(&start);
        }
        if leave_record {
            row.write
                .entry(start)
                .or_insert(WriteRec::Rollback { start });
        }
    }
    /// Somebody found `lock` on key `k`. Decide its fate from the PRIMARY row, which is the single source of truth.
    pub(crate) fn resolve(&mut self, k: Key, lock: &Lock) -> Resolved {
        if !self.holds_lock(k, lock.start) {
            return Resolved::Cleared; // already handled
        }
        if self.bug == Bug::IgnorePrimary {
            if self.now < lock.expires {
                return Resolved::Alive;
            }
            self.st.rolled_back += 1;
            self.rollback_row(k, lock.start, k == lock.primary);
            return Resolved::Cleared;
        }
        let p = lock.primary;
        if let Some(pl) = self.rows[p as usize]
            .lock
            .clone()
            .filter(|pl| pl.start == lock.start)
        {
            if self.now < pl.expires {
                return Resolved::Alive;
            }
            self.st.rolled_back += 1;
            self.rollback_row(p, lock.start, true); // decide ABORT on the primary first ...
            self.rollback_row(k, lock.start, k == p); // ... then clean up
            return Resolved::Cleared;
        }
        let commit = self.rows[p as usize]
            .write
            .range(lock.start..)
            .find(|(_, w)| **w == WriteRec::Put { start: lock.start })
            .map(|(c, _)| *c);
        match commit {
            Some(c) => {
                self.st.rolled_forward += 1;
                self.commit_row(k, lock.start, c);
            }
            None => {
                self.st.rolled_back += 1;
                self.rollback_row(k, lock.start, false);
            }
        }
        Resolved::Cleared
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_locked_row_refuses_a_second_prewrite_and_shows_the_lock() {
        let mut s = Store::new(2, Bug::None);
        let (t1, t2) = (s.timestamp(), s.timestamp());
        s.prewrite(0, 50, t1, 0).unwrap();
        let Err(Some(lock)) = s.prewrite(0, 70, t2, 0) else {
            panic!("the second prewrite must see the first one's lock")
        };
        assert_eq!(lock.start, t1);
        assert!(
            s.read(0, t2).is_err(),
            "a reader after t1 must resolve the lock first"
        );
    }

    #[test]
    fn first_committer_wins() {
        let mut s = Store::new(1, Bug::None);
        let (t1, t2) = (s.timestamp(), s.timestamp());
        s.prewrite(0, 1, t2, 0).unwrap();
        let c = s.timestamp();
        assert!(s.commit_primary(0, t2, c));
        assert_eq!(
            s.prewrite(0, 2, t1, 0).unwrap_err().map(|l| l.start),
            None,
            "a commit after t1's snapshot"
        );
    }

    #[test]
    fn an_expired_lock_is_rolled_back_at_its_primary_and_leaves_a_record() {
        let mut s = Store::new(2, Bug::None);
        let t = s.timestamp();
        s.prewrite(0, 0, t, 0).unwrap();
        s.prewrite(1, 200, t, 0).unwrap();
        let lock = s.rows[1].lock.clone().unwrap();
        assert!(
            matches!(s.resolve(1, &lock), Resolved::Alive),
            "before the TTL the owner may be alive"
        );
        s.now += TTL;
        assert!(matches!(s.resolve(1, &lock), Resolved::Cleared));
        assert_eq!(
            s.rows[0].write.get(&t),
            Some(&WriteRec::Rollback { start: t })
        );
        assert!(s.rows.iter().all(|r| r.lock.is_none() && r.data.len() == 1));
        assert!(
            !s.commit_primary(0, t, s.tso + 1),
            "a late commit finds its lock gone"
        );
    }

    #[test]
    fn a_secondary_left_behind_by_a_committed_primary_is_rolled_forward() {
        let mut s = Store::new(2, Bug::None);
        let t = s.timestamp();
        s.prewrite(0, 60, t, 0).unwrap();
        s.prewrite(1, 140, t, 0).unwrap();
        let c = s.timestamp();
        assert!(s.commit_primary(0, t, c)); // then the client dies before its secondary
        let lock = s.rows[1].lock.clone().unwrap();
        assert!(matches!(s.resolve(1, &lock), Resolved::Cleared));
        let end = s.timestamp();
        assert_eq!(
            (s.snapshot_value(0, end), s.snapshot_value(1, end)),
            (60, 140)
        );
    }
}
