//! The client, as a state machine. Each [`Client::step`] is one RPC, so a scheduler can interleave, pause or kill
//! clients between any two of them.
//!
//! A transfer reads its keys at start_ts, prewrites them (the primary first), takes a commit_ts, commits the primary
//! (THE commit point) and then the secondaries.

use crate::percolator::store::{Lock, Resolved, Store};
use crate::{Key, Ts};

// ---- clients as state machines: each `step` is one RPC, so the scheduler can interleave, pause or kill between any two

#[derive(Clone, Debug)]
pub(crate) struct Txn {
    pub(crate) start: Ts,
    commit: Ts,
    pub(crate) reads: Vec<(Key, i64)>,
    pub(crate) writes: Vec<(Key, i64)>, // writes[0] is the primary
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Kind {
    /// Move `amount` from keys[0] into the others (nothing if funds are short).
    Transfer { amount: i64 },
    /// Read every account.
    Audit,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum PState {
    Begin,
    Reading(usize),
    Prewriting(usize),
    GetCommitTs,
    CommitPrimary,
    CommitSecondary(usize),
    Finished(bool),
}
pub(crate) struct Client {
    pub(crate) kind: Kind,
    keys: Vec<Key>,
    pub(crate) state: PState,
    pub(crate) txn: Txn,
    waited: u32,
}
impl Client {
    pub(crate) fn new(kind: Kind, keys: Vec<Key>) -> Client {
        Client {
            kind,
            keys,
            state: PState::Begin,
            txn: Txn {
                start: 0,
                commit: 0,
                reads: vec![],
                writes: vec![],
            },
            waited: 0,
        }
    }
    /// Label of the boundary we are at, for crash accounting.
    pub(crate) fn boundary(&self) -> &'static str {
        match self.state {
            PState::Begin => "before start_ts",
            PState::Reading(0) => "after start_ts",
            PState::Reading(_) => "between reads",
            PState::Prewriting(0) => "after reads, nothing written",
            PState::Prewriting(1) => "after primary prewrite",
            PState::Prewriting(_) => "between secondary prewrites",
            PState::GetCommitTs => "all prewritten, no commit_ts",
            PState::CommitPrimary => "has commit_ts, primary not committed",
            PState::CommitSecondary(1) => "primary committed, no secondary",
            PState::CommitSecondary(_) => "between secondary commits",
            PState::Finished(_) => "finished",
        }
    }
    /// Clean abort by a LIVE client: remove our own locks, primary first.
    fn abort(&mut self, s: &mut Store) {
        for (i, &(k, _)) in self.txn.writes.iter().enumerate() {
            if s.holds_lock(k, self.txn.start) {
                s.rollback_row(k, self.txn.start, i == 0);
            }
        }
        self.state = PState::Finished(false);
    }
    /// Meet a foreign lock: resolve it, or wait a bounded number of times and then give up.
    fn blocked(&mut self, s: &mut Store, k: Key, lock: &Lock) -> bool {
        match s.resolve(k, lock) {
            Resolved::Cleared => false,
            Resolved::Alive => {
                self.waited += 1;
                s.st.waits += 1;
                self.waited > 12
            }
        }
    }
    pub(crate) fn step(&mut self, s: &mut Store) {
        match self.state {
            PState::Begin => {
                self.txn.start = s.timestamp();
                s.st.started += 1;
                self.state = PState::Reading(0);
            }
            PState::Reading(i) => {
                let k = self.keys[i];
                match s.read(k, self.txn.start) {
                    Ok(v) => {
                        self.txn.reads.push((k, v));
                        self.state = if i + 1 < self.keys.len() {
                            PState::Reading(i + 1)
                        } else {
                            self.after_reads()
                        };
                    }
                    Err(lock) => {
                        if self.blocked(s, k, &lock) {
                            s.st.read_blocked += 1;
                            self.abort(s);
                        }
                    }
                }
            }
            PState::Prewriting(i) => {
                let (k, v) = self.txn.writes[i];
                match s.prewrite(k, v, self.txn.start, self.txn.writes[0].0) {
                    Ok(()) => {
                        self.state = if i + 1 < self.txn.writes.len() {
                            PState::Prewriting(i + 1)
                        } else {
                            PState::GetCommitTs
                        }
                    }
                    Err(Some(lock)) => {
                        // clear it if it is stale so that a later transaction can succeed; we ourselves give up either way
                        s.resolve(k, &lock);
                        self.abort(s);
                    }
                    Err(None) => self.abort(s),
                }
            }
            PState::GetCommitTs => {
                self.txn.commit = s.timestamp();
                self.state = PState::CommitPrimary;
            }
            PState::CommitPrimary => {
                if s.commit_primary(self.txn.writes[0].0, self.txn.start, self.txn.commit) {
                    self.state = if self.txn.writes.len() > 1 {
                        PState::CommitSecondary(1)
                    } else {
                        PState::Finished(true)
                    };
                } else {
                    s.st.aborted_rolled_back += 1;
                    self.abort(s);
                }
            }
            PState::CommitSecondary(i) => {
                s.commit_secondary(self.txn.writes[i].0, self.txn.start, self.txn.commit);
                self.state = if i + 1 < self.txn.writes.len() {
                    PState::CommitSecondary(i + 1)
                } else {
                    PState::Finished(true)
                };
            }
            PState::Finished(_) => {}
        }
    }
    fn after_reads(&mut self) -> PState {
        let Kind::Transfer { amount } = self.kind else {
            return PState::Finished(true);
        };
        let others = self.txn.reads.len() as i64 - 1;
        if self.txn.reads[0].1 < amount * others {
            return PState::Finished(false); // insufficient funds: a business abort, nothing written
        }
        self.txn.writes = self
            .txn
            .reads
            .iter()
            .enumerate()
            .map(|(i, &(k, v))| {
                (
                    k,
                    if i == 0 {
                        v - amount * others
                    } else {
                        v + amount
                    },
                )
            })
            .collect();
        PState::Prewriting(0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::percolator::store::Bug;

    fn run(c: &mut Client, s: &mut Store) {
        while !matches!(c.state, PState::Finished(_)) {
            c.step(s);
        }
    }

    #[test]
    fn a_transfer_walks_every_boundary_and_commits() {
        let mut s = Store::new(3, Bug::None);
        let mut c = Client::new(Kind::Transfer { amount: 5 }, vec![2, 0, 1]);
        let mut seen = vec![c.boundary()];
        while !matches!(c.state, PState::Finished(_)) {
            c.step(&mut s);
            seen.push(c.boundary());
        }
        assert_eq!(c.state, PState::Finished(true));
        assert_eq!(
            seen.len(),
            12,
            "start_ts, 3 reads, 3 prewrites, commit_ts, 3 commits: {seen:?}"
        );
        let end = s.timestamp();
        assert_eq!(
            (0..3).map(|k| s.snapshot_value(k, end)).collect::<Vec<_>>(),
            vec![105, 105, 90]
        );
    }

    #[test]
    fn short_funds_end_the_transfer_without_writing() {
        let mut s = Store::new(3, Bug::None);
        let mut c = Client::new(Kind::Transfer { amount: 60 }, vec![0, 1, 2]);
        run(&mut c, &mut s);
        assert_eq!(c.state, PState::Finished(false));
        assert!(c.txn.writes.is_empty() && s.rows.iter().all(|r| r.lock.is_none()));
    }

    #[test]
    fn an_audit_reads_every_account_and_writes_nothing() {
        let mut s = Store::new(4, Bug::None);
        let mut c = Client::new(Kind::Audit, vec![3, 1, 0, 2]);
        run(&mut c, &mut s);
        assert_eq!(c.state, PState::Finished(true));
        assert_eq!(c.txn.reads.iter().map(|r| r.1).sum::<i64>(), 400);
    }
}
