//! The write-ahead log.

use crate::page::{Op, PAGE_BYTES, Page};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Rec {
    /// Change one slot of one page. Small, and valid only if the page it is applied to is intact and at an earlier LSN.
    Delta { lsn: u64, xid: u32, page: u32, slot: u8, op: Op },
    /// A whole page as it is after this change (a "full-page image"). Replaying it needs nothing from the disk.
    Image { lsn: u64, xid: u32, page: u32, data: Page },
    /// `redo` is the first LSN recovery must replay if it starts from this checkpoint.
    Checkpoint { lsn: u64, redo: u64 },
    Commit { lsn: u64, xid: u32, time: u64 },
    /// A named restore point, as `pg_create_restore_point` writes.
    Point { lsn: u64, name: String },
}

impl Rec {
    pub fn lsn(&self) -> u64 {
        match self {
            Rec::Delta { lsn, .. } | Rec::Image { lsn, .. } | Rec::Checkpoint { lsn, .. } | Rec::Commit { lsn, .. } | Rec::Point { lsn, .. } => *lsn,
        }
    }
    /// Bytes in a real log: an 8 KiB page for an image, a few tens of bytes for everything else.
    pub fn bytes(&self) -> u64 {
        match self {
            Rec::Image { .. } => PAGE_BYTES + 24,
            Rec::Point { name, .. } => 24 + name.len() as u64,
            _ => 32,
        }
    }
}

/// The log: record i has LSN i + 1. Only the first `flushed` records survive a crash.
#[derive(Clone, Default)]
pub struct Wal {
    pub recs: Vec<Rec>,
    pub flushed: usize,
}

impl Wal {
    pub fn end(&self) -> u64 {
        self.recs.len() as u64
    }
    pub fn flush_to(&mut self, lsn: u64) {
        self.flushed = self.flushed.max((lsn as usize).min(self.recs.len()));
    }
    pub fn flush_all(&mut self) {
        self.flushed = self.recs.len();
    }
    pub fn durable(&self) -> Vec<Rec> {
        self.recs[..self.flushed].to_vec()
    }
}
