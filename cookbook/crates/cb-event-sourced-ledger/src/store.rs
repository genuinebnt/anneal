//! The event store: the `EventStore` trait and the in-memory store.
//!
//! `append(stream, expected_version, events)` adds a batch only when the stream is still at the version the
//! writer saw. Otherwise it fails with a `Conflict`: optimistic concurrency, no locks.

use std::collections::HashMap;
use std::io;

use thiserror::Error;

use crate::stored::{NewEvent, Stored, try_decode};

#[derive(Debug, Error)]
pub(crate) enum StoreError {
    #[error("version conflict on {stream}: expected {expected}, actual {actual}")]
    Conflict {
        stream: String,
        expected: u64,
        actual: u64,
    },
    #[error("io: {0}")]
    Io(#[from] io::Error),
    #[error("an earlier write failed: reopen the store")]
    Poisoned,
    #[error("event refused: {0}")]
    BadEvent(String),
}

pub(crate) trait EventStore {
    /// atomically append a batch iff the stream is at `expected` (0 = empty stream)
    fn append(
        &mut self,
        stream: &str,
        expected: u64,
        events: Vec<NewEvent>,
    ) -> Result<Vec<Stored>, StoreError>;
    /// events of one stream with version > `after`
    fn read_stream(&self, stream: &str, after: u64) -> Vec<Stored>;
    /// the global log from position `from` (the subscription primitive)
    fn read_all(&self, from: u64) -> &[Stored];
    fn version(&self, stream: &str) -> u64;
    fn streams(&self) -> Vec<String>;
}

#[derive(Default)]
pub(crate) struct MemStore {
    pub(crate) log: Vec<Stored>,
    by_stream: HashMap<String, Vec<usize>>,
}

impl MemStore {
    /// validate and assign positions WITHOUT mutating, so a durable store can write before it commits to memory
    pub(crate) fn prepare(
        &self,
        stream: &str,
        expected: u64,
        events: Vec<NewEvent>,
    ) -> Result<Vec<Stored>, StoreError> {
        let actual = self.version(stream);
        if actual != expected {
            return Err(StoreError::Conflict {
                stream: stream.into(),
                expected,
                actual,
            });
        }
        let base = self.log.len() as u64;
        let batch: Vec<Stored> = events
            .into_iter()
            .enumerate()
            .map(|(i, e)| Stored {
                pos: base + i as u64,
                stream: stream.into(),
                version: expected + 1 + i as u64,
                cmd: e.cmd,
                print: e.print,
                ts: e.ts,
                schema: e.schema,
                payload: e.payload,
            })
            .collect();
        for s in &batch {
            try_decode(s).map_err(StoreError::BadEvent)?;
        }
        Ok(batch)
    }

    /// a batch read back from disk must continue the log exactly where it stands
    pub(crate) fn accepts(&self, batch: &[Stored]) -> Result<(), String> {
        let mut next: HashMap<&str, u64> = HashMap::new();
        for (i, s) in batch.iter().enumerate() {
            let version = next
                .entry(&s.stream)
                .or_insert_with(|| self.version(&s.stream));
            *version += 1;
            if s.pos != (self.log.len() + i) as u64 || s.version != *version {
                return Err(format!("position {} is out of sequence", s.pos));
            }
            try_decode(s)?;
        }
        Ok(())
    }

    pub(crate) fn commit(&mut self, batch: Vec<Stored>) {
        for s in batch {
            self.by_stream
                .entry(s.stream.clone())
                .or_default()
                .push(self.log.len());
            self.log.push(s);
        }
    }
}

impl EventStore for MemStore {
    fn append(
        &mut self,
        stream: &str,
        expected: u64,
        events: Vec<NewEvent>,
    ) -> Result<Vec<Stored>, StoreError> {
        let batch = self.prepare(stream, expected, events)?;
        self.commit(batch.clone());
        Ok(batch)
    }
    fn read_stream(&self, stream: &str, after: u64) -> Vec<Stored> {
        let idx = self.by_stream.get(stream).map(Vec::as_slice).unwrap_or(&[]);
        idx.iter()
            .skip(after as usize)
            .map(|&i| self.log[i].clone())
            .collect()
    }
    fn read_all(&self, from: u64) -> &[Stored] {
        self.log.get(from as usize..).unwrap_or(&[])
    }
    fn version(&self, stream: &str) -> u64 {
        self.by_stream.get(stream).map_or(0, |v| v.len() as u64)
    }
    fn streams(&self) -> Vec<String> {
        let mut s: Vec<String> = self.by_stream.keys().cloned().collect();
        s.sort();
        s
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::Event;

    fn opened() -> Vec<NewEvent> {
        vec![NewEvent::current(1, 0, &Event::Opened)]
    }

    #[test]
    fn a_stale_append_is_a_conflict_and_changes_nothing() {
        let mut s = MemStore::default();
        s.append("a", 0, opened()).unwrap();
        s.append("b", 0, opened()).unwrap();
        assert!(matches!(
            s.append("a", 0, opened()),
            Err(StoreError::Conflict {
                expected: 0,
                actual: 1,
                ..
            })
        ));
        assert_eq!(s.read_all(0).len(), 2);
        assert_eq!((s.version("a"), s.version("b"), s.version("c")), (1, 1, 0));
    }

    #[test]
    fn positions_are_global_and_versions_per_stream() {
        let mut s = MemStore::default();
        s.append("a", 0, opened()).unwrap();
        s.append("b", 0, opened()).unwrap();
        let one = || NewEvent::current(2, 0, &Event::Deposited { amount: 1 });
        let more = vec![one(), one()];
        let batch = s.append("a", 1, more).unwrap();
        let place: Vec<(u64, u64)> = batch.iter().map(|e| (e.pos, e.version)).collect();
        assert_eq!(place, vec![(2, 2), (3, 3)]);
        assert_eq!(s.read_stream("a", 1).len(), 2);
        assert_eq!(s.streams(), vec!["a", "b"]);
    }
}
