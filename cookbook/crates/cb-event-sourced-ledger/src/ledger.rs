//! Command handling: load the aggregate (latest snapshot + the events after it), decide, append with the expected
//! version, and keep a snapshot every N events.
//!
//! Command ids make retries safe: a known id with the same command is a no-op, a known id with a different
//! command is refused. A refusal decided on stale state is reported as a conflict, never as the answer.

use std::collections::HashMap;

use thiserror::Error;

use crate::domain::{Account, CmdId, Command, DomainError, command_print, decide};
use crate::store::{EventStore, StoreError};
use crate::stored::{NewEvent, fold};

#[derive(Debug, PartialEq)]
pub(crate) enum Outcome {
    Applied(usize),
    Duplicate,
}

#[derive(Debug, Error)]
pub(crate) enum CmdError {
    #[error(transparent)]
    Domain(#[from] DomainError),
    #[error(transparent)]
    Store(#[from] StoreError),
}

pub(crate) fn is_conflict(e: &CmdError) -> bool {
    matches!(e, CmdError::Store(StoreError::Conflict { .. }))
}

pub(crate) struct Ledger<S: EventStore> {
    pub(crate) store: S,
    pub(crate) snaps: HashMap<String, Account>,
    snap_every: u64,
    pub(crate) now: u64,
    pub(crate) snapshot_hits: u64,
}

impl<S: EventStore> Ledger<S> {
    pub(crate) fn new(store: S, snap_every: u64) -> Self {
        Ledger {
            store,
            snaps: HashMap::new(),
            snap_every,
            now: 0,
            snapshot_hits: 0,
        }
    }

    /// latest snapshot (if any) + the tail of events after it
    pub(crate) fn load(&mut self, stream: &str) -> Account {
        let base = self.snaps.get(stream).cloned();
        self.snapshot_hits += base.is_some() as u64;
        let acc = base.unwrap_or_default();
        self.store
            .read_stream(stream, acc.version)
            .iter()
            .fold(acc, fold)
    }

    pub(crate) fn load_full(&self, stream: &str) -> Account {
        self.state_at(stream, u64::MAX)
    }

    /// TIME TRAVEL: the aggregate as it was right after event `version`
    pub(crate) fn state_at(&self, stream: &str, version: u64) -> Account {
        self.store
            .read_stream(stream, 0)
            .iter()
            .take_while(|s| s.version <= version)
            .fold(Account::default(), fold)
    }

    /// One commit attempt against an already-loaded (possibly stale) state. Splitting load from commit lets the simulation
    /// interleave writers between the two, which is exactly where real conflicts come from.
    pub(crate) fn try_commit(
        &mut self,
        stream: &str,
        loaded: &Account,
        id: impl Into<CmdId>,
        cmd: &Command,
    ) -> Result<Outcome, CmdError> {
        let (id, print) = (id.into(), command_print(cmd));
        if let Some(&used) = loaded.cmds.get(&id) {
            return if used == print || used == 0 {
                Ok(Outcome::Duplicate) // idempotent: already handled, answer "fine" without new events
            } else {
                Err(DomainError::IdReused.into())
            };
        }
        let events = match decide(loaded, cmd) {
            Ok(events) => events,
            Err(rule) => {
                // a "no" is only as good as the state it was based on
                let actual = self.store.version(stream);
                if actual != loaded.version {
                    return Err(StoreError::Conflict {
                        stream: stream.into(),
                        expected: loaded.version,
                        actual,
                    }
                    .into());
                }
                return Err(rule.into());
            }
        };
        let new = events
            .iter()
            .map(|e| NewEvent {
                print,
                ..NewEvent::current(id, self.now, e)
            })
            .collect();
        let stored = self.store.append(stream, loaded.version, new)?;
        let next = stored.iter().fold(loaded.clone(), fold);
        // snap_every == 0 means no snapshots
        let crossed = |v: u64| v.checked_div(self.snap_every);
        if crossed(next.version) > crossed(loaded.version) {
            self.snaps.insert(stream.to_owned(), next); // crossed a multiple of N: keep a snapshot
        }
        Ok(Outcome::Applied(stored.len()))
    }

    /// load + commit with retry on conflict (the normal single-threaded path)
    pub(crate) fn execute(
        &mut self,
        stream: &str,
        id: impl Into<CmdId>,
        cmd: &Command,
    ) -> Result<Outcome, CmdError> {
        let id = id.into();
        loop {
            let acc = self.load(stream);
            match self.try_commit(stream, &acc, id, cmd) {
                Err(e) if is_conflict(&e) => continue,
                other => return other,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::MemStore;

    #[test]
    fn a_retry_with_the_same_id_is_a_duplicate_and_appends_nothing() {
        let mut l = Ledger::new(MemStore::default(), 0);
        assert_eq!(
            l.execute("a", 1, &Command::Open).unwrap(),
            Outcome::Applied(1)
        );
        let five = Command::Deposit { amount: 5 };
        assert_eq!(l.execute("a", 2, &five).unwrap(), Outcome::Applied(1));
        assert_eq!(l.execute("a", 2, &five).unwrap(), Outcome::Duplicate);
        assert_eq!((l.store.version("a"), l.load("a").balance), (2, 5));
        assert!(l.snaps.is_empty(), "snap_every 0 means no snapshots");
    }

    #[test]
    fn a_snapshot_is_kept_each_time_a_multiple_of_n_is_crossed() {
        let mut l = Ledger::new(MemStore::default(), 2);
        l.execute("a", 1, &Command::Open).unwrap();
        assert!(!l.snaps.contains_key("a"));
        l.execute("a", 2, &Command::Deposit { amount: 1 }).unwrap();
        assert_eq!(l.snaps["a"].version, 2);
        l.execute("a", 3, &Command::Deposit { amount: 1 }).unwrap();
        assert_eq!(
            l.snaps["a"].version, 2,
            "version 3 crosses no multiple of 2"
        );
        assert_eq!(l.load("a"), l.load_full("a"));
    }
}
