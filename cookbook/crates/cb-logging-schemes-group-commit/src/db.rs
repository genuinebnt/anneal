//! The logging store. Serial transactions update pages in memory and append log records under the chosen scheme.
//! Pages are STOLEN at random (uncommitted data reaches disk) but only after the log covers them (the WAL rule); the
//! log is forced at commit and pages are not (no-force). An abort writes compensation records. Every log append,
//! flush, page write and checkpoint step is an EVENT, so a test can crash the store at any one of them.

use std::collections::{BTreeMap, VecDeque};

use crate::records::{Ck, Op, Page, Rec, SLOTS, Scheme, SlotOp, blank_pages};

pub(crate) struct Rng(u64);
impl Rng {
    pub(crate) fn new(seed: u64) -> Rng {
        Rng(seed)
    }
    pub(crate) fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    pub(crate) fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Master {
    pub(crate) ckpt_lsn: u64,
    pub(crate) redo_start: u64,
    pub(crate) scan_start: u64,
    pub(crate) seq: i64,
}

#[derive(Clone)]
pub(crate) struct Disk {
    pub(crate) pages: Vec<Page>,
    pub(crate) master: Option<Master>,
}

pub(crate) struct TxSpec {
    pub(crate) ops: Vec<Op>,
    pub(crate) abort: bool,
}

pub(crate) struct Crash;

struct TxCtx {
    tx: u32,
    first_lsn: u64,
    undo: Vec<(usize, usize, SlotOp)>, // (page, slot, applied op): rolled back in reverse on abort
    effects: Vec<(usize, i64)>,
    cmds: Vec<Op>,
}

pub(crate) struct Db {
    scheme: Scheme,
    ck: Ck,
    pub(crate) resolve: bool, // logical only: log resolved values instead of raw nondeterministic commands
    pub(crate) mem: Vec<Page>,
    disk: Disk,
    pub(crate) log: VecDeque<Rec>,
    next_lsn: u64,
    pub(crate) flushed: u64,
    dpt: BTreeMap<usize, u64>,
    seq: i64,
    pub(crate) ev: usize,
    crash_at: Option<usize>,
    rng: Rng,
    cur: Option<TxCtx>,
    pub(crate) bytes_appended: u64,
    pub(crate) updates: u64,
    pub(crate) ckpt_pages_flushed: u64,
    pub(crate) commits: Vec<(Vec<(usize, i64)>, u64)>, // (effects, commit lsn) of every committed transaction
    ops_since_ckpt: usize,
    ckpt_pending: bool,
    chaos: bool, // random steals / log flushes
}

/// Redo start point and log truncation point from the dirty page table and the first LSNs of active transactions.
pub(crate) fn redo_points(
    dpt: &BTreeMap<usize, u64>,
    att_first: &[u64],
    next_lsn: u64,
) -> (u64, u64) {
    let redo = dpt.values().copied().min().unwrap_or(next_lsn);
    let scan = att_first.iter().copied().chain([redo]).min().unwrap();
    (redo, scan)
}

impl Db {
    pub(crate) fn new(
        scheme: Scheme,
        ck: Ck,
        seed: u64,
        crash_at: Option<usize>,
        chaos: bool,
    ) -> Db {
        Db {
            scheme,
            ck,
            resolve: true,
            mem: blank_pages(),
            disk: Disk {
                pages: blank_pages(),
                master: None,
            },
            log: VecDeque::new(),
            next_lsn: 1,
            flushed: 0,
            dpt: BTreeMap::new(),
            seq: 0,
            ev: 0,
            crash_at,
            rng: Rng(seed | 1),
            cur: None,
            bytes_appended: 0,
            updates: 0,
            ckpt_pages_flushed: 0,
            commits: Vec::new(),
            ops_since_ckpt: 0,
            ckpt_pending: false,
            chaos,
        }
    }

    fn tick(&mut self) -> Result<(), Crash> {
        self.ev += 1;
        if Some(self.ev) == self.crash_at {
            Err(Crash)
        } else {
            Ok(())
        }
    }

    fn append(&mut self, f: impl FnOnce(u64) -> Rec) -> Result<u64, Crash> {
        self.tick()?;
        let lsn = self.next_lsn;
        self.next_lsn += 1;
        let r = f(lsn);
        self.bytes_appended += r.bytes() as u64;
        self.log.push_back(r);
        Ok(lsn)
    }

    fn flush_log(&mut self) -> Result<(), Crash> {
        self.tick()?;
        self.flushed = self.next_lsn - 1;
        Ok(())
    }

    /// Steal: write one page to disk, even with uncommitted data, but only after the log is durable up to its page LSN (WAL rule).
    fn flush_page(&mut self, p: usize) -> Result<(), Crash> {
        if self.mem[p].lsn > self.flushed {
            self.flush_log()?;
        }
        self.tick()?;
        self.disk.pages[p] = self.mem[p].clone();
        self.dpt.remove(&p);
        Ok(())
    }

    fn key(k: usize) -> (usize, usize) {
        (k / SLOTS, k % SLOTS)
    }

    /// Log and apply one slot update. `clr` marks compensation records written by abort.
    fn update(&mut self, page: usize, slot: usize, op: SlotOp, clr: bool) -> Result<(), Crash> {
        let tx = self.cur.as_ref().unwrap().tx;
        let lsn = match self.scheme {
            Scheme::Physiological => self.append(|lsn| Rec::Physio {
                lsn,
                tx,
                page,
                slot,
                op,
                clr,
            })?,
            Scheme::Physical => {
                let before = self.mem[page].v.clone();
                let mut after = before.clone();
                after[slot] = op.apply(before[slot]);
                self.append(|lsn| Rec::Phys {
                    lsn,
                    tx,
                    page,
                    before,
                    after,
                    clr,
                })?
            }
            Scheme::Logical => 0, // logical logging writes nothing until commit
        };
        let v = &mut self.mem[page].v[slot];
        *v = op.apply(*v);
        if self.scheme != Scheme::Logical {
            self.mem[page].lsn = lsn;
            self.dpt.entry(page).or_insert(lsn);
        }
        Ok(())
    }

    fn exec_op(&mut self, op: Op) -> Result<(), Crash> {
        let key = match op {
            Op::Add(k, _) | Op::Set(k, _) | Op::SetSeq(k) => k,
        };
        let (page, slot) = Self::key(key);
        let old = self.mem[page].v[slot];
        let slot_op = match op {
            Op::Add(_, d) => SlotOp::Add(d),
            Op::Set(_, v) => SlotOp::Set {
                before: old,
                after: v,
            },
            Op::SetSeq(_) => {
                self.seq += 1;
                SlotOp::Set {
                    before: old,
                    after: self.seq,
                }
            }
        };
        let logged_cmd = match (op, slot_op) {
            (Op::SetSeq(k), SlotOp::Set { after, .. }) if self.resolve => Op::Set(k, after),
            (o, _) => o,
        };
        self.update(page, slot, slot_op, false)?;
        let new = self.mem[page].v[slot];
        let c = self.cur.as_mut().unwrap();
        c.undo.push((page, slot, slot_op));
        c.effects.push((key, new));
        c.cmds.push(logged_cmd);
        self.updates += 1;
        self.ops_since_ckpt += 1;
        if self.chaos && self.scheme != Scheme::Logical {
            if self.rng.below(100) < 20 && !self.dpt.is_empty() {
                let pages: Vec<usize> = self.dpt.keys().copied().collect();
                let p = pages[self.rng.below(pages.len())];
                self.flush_page(p)?;
            }
            if self.rng.below(100) < 10 {
                self.flush_log()?;
            }
        }
        if matches!(self.ck, Ck::Blocking | Ck::Fuzzy) && self.ops_since_ckpt >= 9 {
            self.checkpoint()?;
        }
        Ok(())
    }

    fn begin(&mut self, tx: u32) -> Result<(), Crash> {
        let first_lsn = if self.scheme == Scheme::Logical {
            self.next_lsn
        } else {
            self.append(|lsn| Rec::Begin { lsn, tx })?
        };
        self.cur = Some(TxCtx {
            tx,
            first_lsn,
            undo: vec![],
            effects: vec![],
            cmds: vec![],
        });
        Ok(())
    }

    fn commit(&mut self) -> Result<(), Crash> {
        let (tx, cmds) = {
            let c = self.cur.as_ref().unwrap();
            (c.tx, c.cmds.clone())
        };
        let lsn = match self.scheme {
            Scheme::Logical => self.append(|lsn| Rec::Logic { lsn, tx, ops: cmds })?,
            _ => self.append(|lsn| Rec::Commit { lsn, tx })?,
        };
        self.flush_log()?; // force the log at commit; pages are NOT forced (no-force)
        let c = self.cur.take().unwrap();
        self.commits.push((c.effects, lsn));
        Ok(())
    }

    fn abort(&mut self) -> Result<(), Crash> {
        let undo = std::mem::take(&mut self.cur.as_mut().unwrap().undo);
        for (page, slot, op) in undo.into_iter().rev() {
            if self.scheme == Scheme::Logical {
                let v = &mut self.mem[page].v[slot];
                *v = op.undo(*v); // nothing was logged, so rolling back memory is enough
            } else {
                self.update(page, slot, op.inverse(), true)?; // compensation record
            }
        }
        if self.scheme != Scheme::Logical {
            let tx = self.cur.as_ref().unwrap().tx;
            self.append(|lsn| Rec::End { lsn, tx })?;
        }
        self.cur = None;
        Ok(())
    }

    fn checkpoint(&mut self) -> Result<(), Crash> {
        self.ops_since_ckpt = 0;
        self.ckpt_pending = false;
        if self.scheme == Scheme::Logical {
            // transaction-consistent snapshot installed atomically together with its master record
            self.flush_log()?;
            self.tick()?;
            self.disk.pages = self.mem.clone();
            let ckpt = self.next_lsn - 1;
            self.disk.master = Some(Master {
                ckpt_lsn: ckpt,
                redo_start: self.next_lsn,
                scan_start: self.next_lsn,
                seq: self.seq,
            });
            self.log.retain(|r| r.lsn() > ckpt);
            return Ok(());
        }
        if self.ck == Ck::Sharp && self.cur.is_some() {
            self.ckpt_pending = true; // must wait for a transaction boundary
            return Ok(());
        }
        if matches!(self.ck, Ck::Blocking | Ck::Sharp) {
            let dirty: Vec<usize> = self.dpt.keys().copied().collect();
            self.ckpt_pages_flushed += dirty.len() as u64;
            for p in dirty {
                self.flush_page(p)?;
            }
        }
        self.flush_log()?;
        let att: Vec<u64> = self.cur.iter().map(|c| c.first_lsn).collect();
        let (redo_start, scan_start) = redo_points(&self.dpt, &att, self.next_lsn);
        self.tick()?;
        self.disk.master = Some(Master {
            ckpt_lsn: self.next_lsn - 1,
            redo_start,
            scan_start,
            seq: self.seq,
        });
        self.log.retain(|r| r.lsn() >= scan_start); // truncate: older records are needed neither for redo nor for undo
        Ok(())
    }

    pub(crate) fn run(&mut self, wl: &[TxSpec]) -> Result<(), Crash> {
        for (i, t) in wl.iter().enumerate() {
            self.begin(i as u32 + 1)?;
            for &op in &t.ops {
                self.exec_op(op)?;
            }
            if t.abort {
                self.abort()?
            } else {
                self.commit()?
            }
            let want_sharp = (self.ck == Ck::Sharp && (i % 3 == 2)) || self.ckpt_pending;
            if want_sharp || (self.scheme == Scheme::Logical && self.ck != Ck::None && i % 3 == 2) {
                self.checkpoint()?;
            }
        }
        Ok(())
    }

    /// What survives a crash: disk pages + master record + the flushed prefix of the log.
    pub(crate) fn image(&self) -> Image {
        Image {
            disk: self.disk.clone(),
            log: self
                .log
                .iter()
                .filter(|r| r.lsn() <= self.flushed)
                .cloned()
                .collect(),
        }
    }
}

pub(crate) struct Image {
    pub(crate) disk: Disk,
    pub(crate) log: Vec<Rec>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redo_starts_at_the_oldest_dirty_page_and_the_log_is_kept_for_active_transactions() {
        let dpt: BTreeMap<usize, u64> = [(2, 50), (5, 40)].into_iter().collect();
        assert_eq!(redo_points(&dpt, &[45], 60), (40, 40));
        assert_eq!(
            redo_points(&dpt, &[10], 60),
            (40, 10),
            "undo still needs the active transaction's records"
        );
    }

    #[test]
    fn a_stolen_page_forces_the_log_first() {
        let mut db = Db::new(Scheme::Physiological, Ck::None, 1, None, false);
        db.begin(1).ok().unwrap();
        db.exec_op(Op::Add(3, 5)).ok().unwrap();
        assert_eq!(db.flushed, 0, "nothing is forced before commit");
        db.flush_page(0).ok().unwrap();
        assert!(
            db.flushed >= db.mem[0].lsn,
            "the WAL rule: the log covers the page before it reaches disk"
        );
        assert_eq!(
            db.disk.pages[0].v[3], 5,
            "uncommitted data reached the disk (steal)"
        );
    }

    #[test]
    fn the_store_crashes_at_the_chosen_event() {
        let wl = [TxSpec {
            ops: vec![Op::Set(0, 1), Op::Set(1, 2)],
            abort: false,
        }];
        let mut db = Db::new(Scheme::Physiological, Ck::None, 1, Some(3), false);
        assert!(db.run(&wl).is_err());
        assert_eq!(db.ev, 3);
        assert!(
            db.commits.is_empty(),
            "the crash came before the commit record"
        );
    }
}
