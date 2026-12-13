//! A buffer pool over a disk whose page writes can tear, with a log, checkpoints, and three ways of surviving the tear.

use crate::page::{Op, Page};
use crate::wal::{Rec, Wal};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Protect {
    /// Log only small deltas. A torn page cannot be repaired.
    None,
    /// Postgres: the first change to a page after a checkpoint logs the whole page.
    FullPageWrites,
    /// InnoDB: every page write goes to a doublewrite area first, then to its place.
    Doublewrite,
}

#[derive(Debug, PartialEq, Eq)]
pub enum DbError {
    /// The injected crash fired. The engine is gone; hand its disk and durable log to recovery.
    Crashed,
}

/// The one small record the disk keeps in a place that is written atomically (Postgres' pg_control).
#[derive(Clone, Copy, Debug, Default)]
pub struct Control {
    pub ckpt_lsn: u64,
    /// The first LSN to replay when recovering from this checkpoint.
    pub redo: u64,
    pub tli: u32,
}

#[derive(Clone)]
pub struct Disk {
    pub pages: Vec<Page>,
    /// The doublewrite area: pages that were about to be written to their place.
    pub dw: Vec<(usize, Page)>,
    pub control: Control,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Stats {
    pub wal_bytes: u64,
    pub images: u64,
    pub deltas: u64,
    pub page_writes: u64,
    pub dw_writes: u64,
}

pub struct Db {
    pub disk: Disk,
    pub pool: Vec<Page>,
    pub dirty: Vec<bool>,
    pub wal: Wal,
    pub mode: Protect,
    /// The redo pointer of the last checkpoint. A page whose LSN is below it has not been changed since, so its next change needs a full image.
    pub redo: u64,
    pub tli: u32,
    pub next_xid: u32,
    pub clock: u64,
    pub stats: Stats,
    crash_plan: Option<(u64, u8)>,
}

/// What a crash leaves: the disk as it was, and the part of the log that was flushed.
pub struct Crashed {
    pub disk: Disk,
    pub wal: Vec<Rec>,
}

impl Db {
    pub fn new(pages: usize, mode: Protect) -> Db {
        Db {
            disk: Disk { pages: vec![Page::zero(); pages], dw: vec![], control: Control { ckpt_lsn: 0, redo: 1, tli: 1 } },
            pool: vec![Page::zero(); pages],
            dirty: vec![false; pages],
            wal: Wal::default(),
            mode,
            redo: 1,
            tli: 1,
            next_xid: 1,
            clock: 0,
            stats: Stats::default(),
            crash_plan: None,
        }
    }

    /// An engine over recovered state, as recovery and restore build it.
    #[allow(clippy::too_many_arguments)]
    pub fn from_parts(disk: Disk, pool: Vec<Page>, dirty: Vec<bool>, wal: Wal, mode: Protect, tli: u32, next_xid: u32, clock: u64) -> Db {
        let redo = disk.control.redo;
        Db { disk, pool, dirty, wal, mode, redo, tli, next_xid, clock, stats: Stats::default(), crash_plan: None }
    }

    pub fn append(&mut self, rec: Rec) -> u64 {
        self.stats.wal_bytes += rec.bytes();
        match rec {
            Rec::Image { .. } => self.stats.images += 1,
            Rec::Delta { .. } => self.stats.deltas += 1,
            _ => {}
        }
        self.wal.recs.push(rec);
        self.wal.end()
    }

    pub fn begin(&mut self) -> u32 {
        self.next_xid += 1;
        self.next_xid - 1
    }

    /// Change one slot. The log record is written first (in memory; durable at the next flush), then the buffered page changes.
    pub fn write(&mut self, xid: u32, page: usize, slot: usize, op: Op) -> u64 {
        let lsn = self.wal.end() + 1;
        let mut p = self.pool[page];
        let first_since_checkpoint = (p.lsn() as u64) < self.redo;
        p.apply(slot, op);
        p.seal(lsn as u32);
        let rec = if self.mode == Protect::FullPageWrites && first_since_checkpoint {
            Rec::Image { lsn, xid, page: page as u32, data: p }
        } else {
            Rec::Delta { lsn, xid, page: page as u32, slot: slot as u8, op }
        };
        self.append(rec);
        self.pool[page] = p;
        self.dirty[page] = true;
        lsn
    }

    /// Commit: write the commit record and flush the log up to it. This is the only point at which a transaction becomes durable.
    pub fn commit(&mut self, xid: u32) -> u64 {
        self.clock += 1;
        let lsn = self.append(Rec::Commit { lsn: self.wal.end() + 1, xid, time: self.clock });
        self.wal.flush_to(lsn);
        lsn
    }

    pub fn restore_point(&mut self, name: &str) -> u64 {
        let lsn = self.append(Rec::Point { lsn: self.wal.end() + 1, name: name.to_string() });
        self.wal.flush_to(lsn);
        lsn
    }

    /// Fire a crash during the `n`th page write from now (1 is the next one), leaving only the sectors in `mask` written.
    pub fn arm_crash(&mut self, n: u64, mask: u8) {
        self.crash_plan = Some((n, mask));
    }

    /// Write one dirty page to its place. WAL-before-data: the log up to the page's LSN is flushed first.
    pub fn flush_page(&mut self, p: usize) -> Result<(), DbError> {
        if !self.dirty[p] {
            return Ok(());
        }
        let page = self.pool[p];
        self.wal.flush_to(page.lsn() as u64);
        if self.mode == Protect::Doublewrite {
            self.disk.dw.retain(|(q, _)| *q != p);
            self.disk.dw.push((p, page)); // a sequential write to a separate area, assumed to survive
            self.stats.dw_writes += 1;
        }
        self.stats.page_writes += 1;
        if let Some((n, mask)) = self.crash_plan {
            if n <= 1 {
                self.disk.pages[p] = Page::torn(&self.disk.pages[p], &page, mask);
                return Err(DbError::Crashed);
            }
            self.crash_plan = Some((n - 1, mask));
        }
        self.disk.pages[p] = page;
        self.dirty[p] = false;
        self.disk.dw.retain(|(q, _)| *q != p);
        Ok(())
    }

    /// The background writer: flush the next `count` dirty pages, starting the search at page `from`.
    pub fn background_write(&mut self, from: usize, count: usize) -> Result<(), DbError> {
        let n = self.pool.len();
        let mut done = 0;
        for i in 0..n {
            let p = (from + i) % n;
            if self.dirty[p] {
                self.flush_page(p)?;
                done += 1;
                if done >= count {
                    break;
                }
            }
        }
        Ok(())
    }

    /// A checkpoint: remember where recovery would have to start, write every dirty page, log the checkpoint, and only then move
    /// the control record. A crash before the last step leaves the previous checkpoint in force.
    pub fn checkpoint(&mut self) -> Result<(), DbError> {
        let redo = self.wal.end() + 1;
        self.redo = redo; // from now on, the first change to each page is logged as an image again
        for p in 0..self.pool.len() {
            self.flush_page(p)?;
        }
        let lsn = self.append(Rec::Checkpoint { lsn: self.wal.end() + 1, redo });
        self.wal.flush_to(lsn);
        self.disk.control = Control { ckpt_lsn: lsn, redo, tli: self.tli };
        Ok(())
    }

    /// Power loss: the buffer pool and the unflushed tail of the log are gone.
    pub fn crash(self) -> Crashed {
        Crashed { wal: self.wal.durable(), disk: self.disk }
    }

    /// Pages on the disk or in the pool whose checksum fails.
    pub fn damaged_pages(&self) -> Vec<usize> {
        (0..self.pool.len()).filter(|&p| !self.pool[p].ok()).collect()
    }
}
