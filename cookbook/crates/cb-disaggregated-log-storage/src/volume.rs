//! The volume (six segments, three zones), the primary that writes to it, and crash recovery of the primary.

use crate::segment::{Lsn, Op, Page, Record, SegError, Segment};
use std::collections::{BTreeMap, BTreeSet};

pub const N: usize = 6;
/// Write quorum. Any two write quorums overlap (4 + 4 > 6), so two writers cannot both commit without seeing each other's epoch.
pub const WRITE_Q: usize = 4;
/// Read (recovery) quorum. A read quorum and a write quorum overlap (3 + 4 > 6), so recovery sees every durable record.
pub const READ_Q: usize = 3;
/// Segment i lives in zone AZ[i]. Losing a zone loses two segments and leaves four: writes continue.
pub const AZ: [usize; N] = [0, 0, 1, 1, 2, 2];
pub const PAGE_BYTES: usize = 8192;

#[derive(Debug, PartialEq, Eq)]
pub enum WriteError {
    /// A newer primary exists: this one must stop.
    Fenced,
    /// Too many records are in flight beyond the VDL (the LSN allocation limit): wait for acks.
    Backpressure,
    /// The quorum was not reached in the allowed number of retries.
    NoQuorum,
}

#[derive(Debug, PartialEq, Eq)]
pub enum ReadError {
    /// A read point above the VDL could show half a mini-transaction.
    AboveVdl,
    /// No reachable segment holds the history needed.
    Unavailable,
}

pub struct Volume {
    pub segs: Vec<Segment>,
    pub down: BTreeSet<usize>,
    pub drop_pct: u64,
    /// (epoch, VDL) of every recovery: what a segment that was down must truncate to when it comes back.
    pub epoch_log: Vec<(u64, Lsn)>,
    pub records_sent: u64,
    pub gossiped: u64,
    pub reads_served: [u64; N],
    rng: u64,
}

impl Volume {
    pub fn new(seed: u64) -> Volume {
        Volume {
            segs: vec![Segment::default(); N],
            down: BTreeSet::new(),
            drop_pct: 0,
            epoch_log: vec![],
            records_sent: 0,
            gossiped: 0,
            reads_served: [0; N],
            rng: seed | 1,
        }
    }

    pub fn chance(&mut self, pct: u64) -> bool {
        self.rng ^= self.rng << 13;
        self.rng ^= self.rng >> 7;
        self.rng ^= self.rng << 17;
        self.rng % 100 < pct
    }

    pub fn live(&self) -> Vec<usize> {
        (0..N).filter(|i| !self.down.contains(i)).collect()
    }

    pub fn fail_segment(&mut self, i: usize) {
        self.down.insert(i);
    }

    pub fn fail_zone(&mut self, az: usize) {
        for (i, z) in AZ.iter().enumerate() {
            if *z == az {
                self.down.insert(i);
            }
        }
    }

    /// A segment comes back with whatever it had on disk. Before it serves anything it learns the truncations it missed.
    pub fn restore_segment(&mut self, i: usize) {
        self.down.remove(&i);
        for &(e, vdl) in &self.epoch_log {
            if e > self.segs[i].epoch {
                self.segs[i].truncate(e, vdl);
            }
        }
    }

    /// Anti-entropy: every live segment copies the records it is missing from the others. This is how a segment that was down or
    /// lost a message catches up without the primary resending anything.
    pub fn gossip(&mut self) {
        let live = self.live();
        for &i in &live {
            for &j in &live {
                if i == j {
                    continue;
                }
                let missing: Vec<Record> =
                    self.segs[j].records.iter().filter(|(l, _)| **l > self.segs[i].floor && !self.segs[i].records.contains_key(l)).map(|(_, r)| *r).collect();
                let e = self.segs[j].epoch;
                for r in missing {
                    if self.segs[i].put(r, e).is_ok() {
                        self.gossiped += 1;
                    }
                }
            }
        }
    }

    /// Ask storage to drop history below `floor`. The caller promises no reader needs a read point below it.
    pub fn gc(&mut self, floor: Lsn) {
        for i in self.live() {
            self.segs[i].gc(floor);
        }
    }

    pub fn coalesce(&mut self) {
        for i in self.live() {
            self.segs[i].coalesce();
        }
    }
}

struct Inflight {
    rec: Record,
    acked: BTreeSet<usize>,
}

pub struct Primary {
    pub epoch: u64,
    next_lsn: Lsn,
    log: BTreeMap<Lsn, Inflight>,
    pub vcl: Lsn,
    pub vdl: Lsn,
    /// LSN allocation limit: the most records the primary lets run ahead of the VDL.
    pub lal: u64,
    pub fenced: bool,
}

impl Primary {
    pub fn new(epoch: u64) -> Primary {
        Primary { epoch, next_lsn: 1, log: BTreeMap::new(), vcl: 0, vdl: 0, lal: 1000, fenced: false }
    }

    /// Allocate the next LSN and send the record to every segment. It is not durable until four have acknowledged it.
    pub fn write(&mut self, v: &mut Volume, page: u32, op: Op, cpl: bool) -> Result<Lsn, WriteError> {
        if self.fenced {
            return Err(WriteError::Fenced);
        }
        if self.next_lsn - self.vdl > self.lal {
            return Err(WriteError::Backpressure);
        }
        let lsn = self.next_lsn;
        self.next_lsn += 1;
        self.log.insert(lsn, Inflight { rec: Record { lsn, page, op, cpl }, acked: BTreeSet::new() });
        for s in 0..N {
            self.send(v, lsn, s);
        }
        self.advance();
        if self.fenced {
            return Err(WriteError::Fenced);
        }
        Ok(lsn)
    }

    fn send(&mut self, v: &mut Volume, lsn: Lsn, s: usize) {
        let Some(f) = self.log.get_mut(&lsn) else { return };
        if v.down.contains(&s) || f.acked.contains(&s) || v.chance(v.drop_pct) {
            return;
        }
        v.records_sent += 1;
        match v.segs[s].put(f.rec, self.epoch) {
            Err(_) => self.fenced = true,
            Ok(_) => {
                // The acknowledgement can be lost as well; the record then stays stored but unacknowledged, and is sent again.
                let lost = v.chance(v.drop_pct);
                if !lost {
                    f.acked.insert(s);
                }
            }
        }
    }

    /// Move the VCL over every durable record in order, and the VDL to the last consistency point passed.
    fn advance(&mut self) {
        while let Some(f) = self.log.get(&(self.vcl + 1)) {
            if f.acked.len() < WRITE_Q {
                break;
            }
            self.vcl += 1;
            if f.rec.cpl {
                self.vdl = self.vcl;
            }
            self.log.remove(&self.vcl);
        }
    }

    /// Resend every record that is not durable to the segments that have not acknowledged it.
    pub fn tick(&mut self, v: &mut Volume) {
        let pending: Vec<Lsn> = self.log.keys().copied().collect();
        for lsn in pending {
            for s in 0..N {
                self.send(v, lsn, s);
            }
        }
        self.advance();
    }

    /// Commit: wait until the VDL covers `lsn`. A commit is acknowledged to the client only when this returns Ok.
    pub fn commit(&mut self, v: &mut Volume, lsn: Lsn, max_ticks: usize) -> Result<(), WriteError> {
        for _ in 0..=max_ticks {
            if self.fenced {
                return Err(WriteError::Fenced);
            }
            if self.vdl >= lsn {
                return Ok(());
            }
            self.tick(v);
        }
        if self.fenced { Err(WriteError::Fenced) } else { Err(WriteError::NoQuorum) }
    }

    /// Read a page as of `lsn`. One segment is enough: the primary knows which segments are complete up to the read point, so no
    /// quorum read is needed. Here that knowledge is replaced by asking segments in turn.
    pub fn read(&self, v: &mut Volume, page: u32, lsn: Lsn) -> Result<Page, ReadError> {
        if lsn > self.vdl {
            return Err(ReadError::AboveVdl);
        }
        for s in v.live() {
            match v.segs[s].read_page(page, lsn) {
                Ok(p) => {
                    v.reads_served[s] += 1;
                    return Ok(p);
                }
                Err(SegError::NotReady) | Err(SegError::TooOld) | Err(SegError::Fenced) => continue,
            }
        }
        Err(ReadError::Unavailable)
    }

    /// Crash recovery of a new primary. Reads three or more live segments, no replay of the log and no page I/O.
    pub fn recover(v: &mut Volume) -> Result<Primary, ReadError> {
        let live = v.live();
        if live.len() < READ_Q {
            return Err(ReadError::Unavailable);
        }
        // 1. Fence. After this, at most N - live.len() <= 3 segments accept the old epoch, fewer than a write quorum.
        let epoch = v.segs.iter().map(|s| s.epoch).chain(v.epoch_log.iter().map(|e| e.0)).max().unwrap_or(0) + 1;
        for &i in &live {
            v.segs[i].epoch = epoch;
        }
        // 2. Find the end of the log. Everything at or below the highest floor was durable (it was garbage collected).
        let base = live.iter().map(|&i| v.segs[i].floor).max().unwrap();
        let mut union: BTreeMap<Lsn, Record> = BTreeMap::new();
        for &i in &live {
            for (l, r) in &v.segs[i].records {
                union.insert(*l, *r);
            }
        }
        let mut vcl = base;
        let mut vdl = base;
        while let Some(r) = union.get(&(vcl + 1)) {
            vcl += 1;
            if r.cpl {
                vdl = vcl;
            }
        }
        // 3. Truncate above the VDL on every live segment and remember it for the ones that are down.
        for &i in &live {
            v.segs[i].truncate(epoch, vdl);
        }
        v.epoch_log.push((epoch, vdl));
        // 4. Repair: every live segment gets every record up to the VDL.
        for l in base + 1..=vdl {
            let r = union[&l];
            for &i in &live {
                let _ = v.segs[i].put(r, epoch);
            }
        }
        Ok(Primary { epoch, next_lsn: vdl + 1, log: BTreeMap::new(), vcl: vdl, vdl, lal: 1000, fenced: false })
    }
}
