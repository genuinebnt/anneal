//! One storage segment: a replica of the volume's log that can also produce any page as of any LSN it has complete history for.

use std::collections::{BTreeMap, BTreeSet};

pub type Lsn = u64;
pub type Page = [u64; 8];

/// A redo record: the change to one page, as a function of the page's previous contents.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Op {
    Set { slot: u8, val: u64 },
    /// Not idempotent: applying it twice adds twice. This is why records must be applied exactly once, in LSN order.
    Add { slot: u8, delta: u64 },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Record {
    pub lsn: Lsn,
    pub page: u32,
    pub op: Op,
    /// A consistency point: the last record of a mini-transaction (for example both halves of a page split). The volume is only
    /// readable up to a consistency point, never in the middle of one.
    pub cpl: bool,
}

/// Size of a record on the wire, for the network-bytes comparison: 8 (lsn) + 4 (page) + 1 + 1 (slot) + 8 (value) + 1 (cpl) + framing.
pub const RECORD_BYTES: usize = 32;

pub fn apply(p: &mut Page, op: &Op) {
    match *op {
        Op::Set { slot, val } => p[slot as usize % 8] = val,
        Op::Add { slot, delta } => p[slot as usize % 8] = p[slot as usize % 8].wrapping_add(delta),
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum SegError {
    /// The writer's epoch is older than one this segment has seen: a newer primary exists.
    Fenced,
    /// This segment has not got every record up to the requested LSN yet.
    NotReady,
    /// The history below the garbage-collection floor is gone.
    TooOld,
}

#[derive(Clone, Default)]
pub struct Segment {
    pub records: BTreeMap<Lsn, Record>,
    /// (page, lsn) of every record, so a page's history can be found without scanning the whole log.
    index: BTreeSet<(u32, Lsn)>,
    /// A materialised page: its contents after applying every record up to and including this LSN.
    images: BTreeMap<(u32, Lsn), Page>,
    pub epoch: u64,
    /// Every record above `floor` up to `scl` is present. Records at or below the floor were garbage collected.
    pub floor: Lsn,
    pub scl: Lsn,
    pub applied_for_reads: u64,
}

impl Segment {
    /// Store a record. Records may arrive out of order and more than once; storing the same record again changes nothing.
    pub fn put(&mut self, r: Record, epoch: u64) -> Result<Lsn, SegError> {
        if epoch < self.epoch {
            return Err(SegError::Fenced);
        }
        self.epoch = epoch;
        if r.lsn > self.floor {
            self.records.insert(r.lsn, r);
            self.index.insert((r.page, r.lsn));
        }
        self.advance_scl();
        Ok(self.scl)
    }

    fn advance_scl(&mut self) {
        while self.records.contains_key(&(self.scl + 1)) {
            self.scl += 1;
        }
    }

    /// Fence the segment against writers with an older epoch and drop every record above `above`: those were never durable.
    pub fn truncate(&mut self, epoch: u64, above: Lsn) {
        self.epoch = self.epoch.max(epoch);
        let gone: Vec<(Lsn, u32)> = self.records.range(above + 1..).map(|(l, r)| (*l, r.page)).collect();
        for (l, p) in gone {
            self.records.remove(&l);
            self.index.remove(&(p, l));
        }
        self.images.retain(|(_, l), _| *l <= above);
        self.scl = self.scl.min(above);
        self.advance_scl();
    }

    /// The page as of `lsn`: the newest image at or below it, then the page's later records in order.
    pub fn read_page(&mut self, page: u32, lsn: Lsn) -> Result<Page, SegError> {
        if lsn < self.floor {
            return Err(SegError::TooOld);
        }
        if lsn > self.scl {
            return Err(SegError::NotReady);
        }
        let (mut p, from) = match self.images.range((page, 0)..=(page, lsn)).next_back() {
            Some(((_, l), img)) => (*img, *l),
            None => ([0; 8], 0),
        };
        if from < lsn {
            for (_, l) in self.index.range((page, from + 1)..=(page, lsn)) {
                apply(&mut p, &self.records[l].op);
                self.applied_for_reads += 1;
            }
        }
        Ok(p)
    }

    /// Materialise an image of every page that has records, as of the current SCL. Later reads replay only what came after it.
    pub fn coalesce(&mut self) {
        let at = self.scl;
        let pages: BTreeSet<u32> = self.index.iter().map(|(p, _)| *p).collect();
        for p in pages {
            if let Ok(img) = self.read_page(p, at) {
                self.images.insert((p, at), img);
            }
        }
    }

    /// Forget history at or below `floor`, keeping an image of every page at it. Reads below the floor are no longer possible, which
    /// is why the primary must say what the oldest read point in use is before storage may do this.
    pub fn gc(&mut self, floor: Lsn) {
        if floor <= self.floor || floor > self.scl {
            return;
        }
        let pages: BTreeSet<u32> = self.index.iter().map(|(p, _)| *p).collect();
        for p in pages {
            if let Ok(img) = self.read_page(p, floor) {
                self.images.insert((p, floor), img);
            }
        }
        let old: Vec<(Lsn, u32)> = self.records.range(..=floor).map(|(l, r)| (*l, r.page)).collect();
        for (l, p) in old {
            self.records.remove(&l);
            self.index.remove(&(p, l));
        }
        self.images.retain(|(_, l), _| *l >= floor);
        self.floor = floor;
    }

    pub fn max_lsn(&self) -> Lsn {
        self.records.keys().next_back().copied().unwrap_or(self.floor)
    }
    pub fn image_count(&self) -> usize {
        self.images.len()
    }
}
