//! The engine: transactions over one storage scheme, under one concurrency control and one GC mode.
//!
//! - MVTO: a transaction's timestamp is its version stamp; writes install uncommitted versions in place, and a write
//!   aborts if a younger transaction already read the newest version or a newer one exists.
//! - MVOCC-lite: snapshot reads, writes buffered privately, first-committer-wins validation, then install.
//!
//! Every read is compared with a trivial oracle (a map of committed rows per key and timestamp), and the engine keeps
//! a logical secondary index on column 0.

mod gc; // the watermark, the three collectors, and the final check

use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};

use crate::storage::{Scheme, Storage, make_store};
use crate::visibility::{Entry, Stamp, TxState, TxTable, resolve, visible};
use crate::{COLS, Row, Ts};

/// The concurrency control.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Cc {
    Mvto,
    MvoccLite,
}

/// The garbage collector.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Gc {
    Off,
    Cooperative,
    Vacuum,
    Epoch,
}
/// Every GC mode, in table order.
pub(crate) const GCS: [Gc; 4] = [Gc::Off, Gc::Cooperative, Gc::Vacuum, Gc::Epoch];

/// One operation of a history: read a key, write a column of a key, commit or abort.
#[derive(Clone, Copy, Debug)]
pub enum Kind {
    Read(usize),
    Write(usize, usize, i64),
    Commit,
    Abort,
}

struct Tx {
    id: usize,
    snap: Ts,
    writes: Vec<usize>,         // MVTO: keys with an installed version
    ws: BTreeMap<usize, Row>,   // MVOCC: private workspace
    pend: BTreeMap<usize, Row>, // what the oracle believes this transaction wrote
}

#[derive(Default)]
pub(crate) struct Stats {
    pub(crate) reads: u64,
    pub(crate) read_steps: u64,
    pub(crate) old_reads: u64,
    pub(crate) old_steps: u64,
    pub(crate) commits: u64,
    pub(crate) aborts: u64,
    pub(crate) installs: u64,
    pub(crate) index_col_changes: u64,
    pub(crate) gc_examined: u64,
    pub(crate) gc_removed: u64,
    pub(crate) peak_bytes: usize,
}

/// An MVCC engine: one concurrency control, one GC mode, one storage scheme, plus the oracle it is checked against.
pub struct Eng {
    cc: Cc,
    gc: Gc,
    pub(crate) store: Box<dyn Storage>,
    pub(crate) tt: TxTable,
    clock: Ts,
    next_id: usize,
    rts: Vec<Ts>,
    slots: Vec<Option<Tx>>,
    oracle: Vec<BTreeMap<Ts, Row>>,
    epoch_q: VecDeque<(Ts, Vec<usize>)>,
    sec: BTreeMap<i64, BTreeSet<usize>>, // logical secondary index on column 0: value -> primary keys (superset)
    paranoid: bool,
    pub(crate) st: Stats,
    pub(crate) trace: Vec<(u8, Row)>,
}

impl Eng {
    /// An engine over `keys` rows with `slots` concurrent transaction slots. `paranoid` checks every GC pass.
    pub fn new(cc: Cc, gc: Gc, scheme: Scheme, keys: usize, slots: usize, paranoid: bool) -> Eng {
        let mut e = Eng {
            cc,
            gc,
            store: make_store(scheme),
            tt: HashMap::new(),
            clock: 0,
            next_id: 1,
            rts: vec![0; keys],
            slots: (0..slots).map(|_| None).collect(),
            oracle: vec![BTreeMap::new(); keys],
            epoch_q: VecDeque::new(),
            sec: BTreeMap::new(),
            paranoid,
            st: Stats::default(),
            trace: Vec::new(),
        };
        for k in 0..keys {
            let mut row = [0i64; COLS];
            row[0] = (k % 6) as i64;
            row[1] = k as i64;
            e.store.load(k, row);
            e.oracle[k].insert(0, row);
            e.sec.entry(row[0]).or_default().insert(k);
        }
        e
    }

    /// The oldest snapshot any active transaction can read: versions dead before it are garbage.
    pub(crate) fn watermark(&self) -> Ts {
        self.slots
            .iter()
            .flatten()
            .map(|t| t.snap)
            .min()
            .unwrap_or(self.clock)
    }

    /// Starts a transaction in `slot` with a fresh snapshot.
    pub fn begin(&mut self, slot: usize) {
        let id = self.next_id;
        self.next_id += 1;
        let snap = match self.cc {
            Cc::Mvto => {
                self.clock += 1; // MVTO: the start timestamp IS the version stamp
                self.clock
            }
            Cc::MvoccLite => self.clock, // snapshot = last commit timestamp
        };
        self.tt.insert(
            id,
            Entry {
                ts: snap,
                state: TxState::Active,
            },
        );
        self.slots[slot] = Some(Tx {
            id,
            snap,
            writes: vec![],
            ws: BTreeMap::new(),
            pend: BTreeMap::new(),
        });
    }

    fn oracle_read(&self, slot: usize, k: usize) -> Row {
        let tx = self.slots[slot].as_ref().unwrap();
        tx.pend
            .get(&k)
            .copied()
            .unwrap_or_else(|| *self.oracle[k].range(..=tx.snap).next_back().unwrap().1)
    }

    /// Reads key `k` in the transaction of `slot`. `Err` on a conflict: the caller then aborts it, as [`Eng::step`] does.
    #[allow(clippy::result_unit_err)] // `Err(())` only says "this transaction must abort"
    pub fn read(&mut self, slot: usize, k: usize) -> Result<Row, ()> {
        let tx = self.slots[slot].as_ref().unwrap();
        if let Some(r) = tx.ws.get(&k) {
            return Ok(*r); // read-your-writes from the private workspace
        }
        let (id, snap) = (tx.id, tx.snap);
        let tt = &self.tt;
        let l = self
            .store
            .lookup(k, &mut |b, e| visible(tt, id, snap, b, e));
        self.st.reads += 1;
        self.st.read_steps += l.steps as u64;
        if slot == 0 {
            self.st.old_reads += 1;
            self.st.old_steps += l.steps as u64;
        }
        if l.conflict {
            return Err(());
        }
        let row = l
            .row
            .expect("a visible version must exist (GC must never remove it)");
        if self.cc == Cc::Mvto && l.end == Stamp::Inf {
            self.rts[k] = self.rts[k].max(snap); // the newest version was read at snap: older writers must now abort
        }
        assert_eq!(
            row,
            self.oracle_read(slot, k),
            "read differs from oracle ({:?}, key {k})",
            self.store.name()
        );
        Ok(row)
    }

    /// Sets column `col` of key `k` to `v`. `Err` on a conflict: the caller then aborts the transaction.
    #[allow(clippy::result_unit_err)] // `Err(())` only says "this transaction must abort"
    pub fn write(&mut self, slot: usize, k: usize, col: usize, v: i64) -> Result<(), ()> {
        let (id, snap) = {
            let tx = self.slots[slot].as_ref().unwrap();
            (tx.id, tx.snap)
        };
        let mut row;
        match self.cc {
            Cc::Mvto => {
                let (nb, nrow) = self.store.newest(k);
                row = nrow;
                row[col] = v;
                if nb == Stamp::Tx(id) {
                    self.store.overwrite_newest(k, row);
                } else {
                    match resolve(&self.tt, nb) {
                        Some((b, TxState::Committed)) if b <= snap && self.rts[k] <= snap => {}
                        _ => return Err(()), // newer version exists / younger reader saw the old one / uncommitted by someone else
                    }
                    self.st.installs += 1;
                    self.st.index_col_changes += (col == 0 && nrow[0] != v) as u64;
                    self.store.install(k, row, id);
                    self.rts[k] = snap;
                    self.slots[slot].as_mut().unwrap().writes.push(k);
                }
            }
            Cc::MvoccLite => {
                row = self.read(slot, k)?;
                row[col] = v;
                self.slots[slot].as_mut().unwrap().ws.insert(k, row);
            }
        }
        if col == 0 {
            self.sec.entry(v).or_default().insert(k); // logical index: entries are only ever added here, cleaned by GC
        }
        let base = self.oracle_read(slot, k);
        let mut orow = base;
        orow[col] = v;
        debug_assert_eq!(orow, row);
        self.slots[slot].as_mut().unwrap().pend.insert(k, orow);
        Ok(())
    }

    /// Commits and returns the commit timestamp. `Err` if validation fails: the transaction is then aborted and its
    /// slot freed.
    #[allow(clippy::result_unit_err)] // `Err(())` only says "this transaction must abort"
    pub fn commit(&mut self, slot: usize) -> Result<Ts, ()> {
        let tx = self.slots[slot].take().unwrap();
        let stamp_ts;
        match self.cc {
            Cc::Mvto => {
                stamp_ts = tx.snap;
                self.tt.get_mut(&tx.id).unwrap().state = TxState::Committed; // O(1): readers resolve Tx(id) lazily
                if !tx.writes.is_empty() {
                    self.epoch_q.push_back((stamp_ts, tx.writes.clone()));
                }
            }
            Cc::MvoccLite => {
                for &k in tx.ws.keys() {
                    let (nb, _) = self.store.newest(k);
                    match resolve(&self.tt, nb) {
                        Some((b, TxState::Committed)) if b <= tx.snap => {}
                        _ => {
                            self.tt.get_mut(&tx.id).unwrap().state = TxState::Aborted;
                            return Err(()); // first committer wins
                        }
                    }
                }
                self.clock += 1;
                stamp_ts = self.clock;
                *self.tt.get_mut(&tx.id).unwrap() = Entry {
                    ts: stamp_ts,
                    state: TxState::Committed,
                };
                for (&k, &row) in &tx.ws {
                    self.st.installs += 1;
                    self.st.index_col_changes += (self.store.newest(k).1[0] != row[0]) as u64;
                    self.store.install(k, row, tx.id);
                }
                if !tx.ws.is_empty() {
                    self.epoch_q
                        .push_back((stamp_ts, tx.ws.keys().copied().collect()));
                }
            }
        }
        for (&k, &row) in &tx.pend {
            self.oracle[k].insert(stamp_ts, row);
        }
        self.st.commits += 1;
        Ok(stamp_ts)
    }

    /// Aborts the transaction of `slot` and undoes what it installed.
    pub(crate) fn abort(&mut self, slot: usize) {
        let tx = self.slots[slot].take().unwrap();
        for &k in tx.writes.iter().rev() {
            self.store.rollback(k);
        }
        self.tt.get_mut(&tx.id).unwrap().state = TxState::Aborted;
        self.st.aborts += 1;
    }

    /// Runs operation `kind` for `slot` (beginning a transaction if the slot is empty), then the GC mode's work.
    /// `i` is the step number, which paces vacuum and epoch GC.
    pub fn step(&mut self, slot: usize, kind: Kind, i: usize) {
        if self.slots[slot].is_none() {
            self.begin(slot);
            self.trace.push((0, [0; COLS]));
            return;
        }
        let out = match kind {
            Kind::Read(k) => match self.read(slot, k) {
                Ok(r) => (1, r),
                Err(()) => (9, [0; COLS]),
            },
            Kind::Write(k, c, v) => match self.write(slot, k, c, v) {
                Ok(()) => (2, [0; COLS]),
                Err(()) => (9, [0; COLS]),
            },
            Kind::Commit => match self.commit(slot) {
                Ok(ts) => (3, [ts as i64; COLS]),
                Err(()) => (9, [0; COLS]),
            },
            Kind::Abort => {
                self.abort(slot);
                (4, [0; COLS])
            }
        };
        if out.0 == 9 && self.slots[slot].is_some() {
            self.abort(slot); // the engine aborted the transaction: roll back and free the slot
        }
        self.trace.push(out);
        match (self.gc, kind) {
            (Gc::Cooperative, Kind::Read(k)) => self.collect(&[k]),
            (Gc::Vacuum, _) if i.is_multiple_of(40) => {
                let all: Vec<usize> = (0..self.rts.len()).collect();
                self.collect(&all);
            }
            (Gc::Epoch, _) if i.is_multiple_of(10) => self.epoch_collect(),
            _ => {}
        }
        if i.is_multiple_of(16) {
            self.st.peak_bytes = self.st.peak_bytes.max(self.store.bytes());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mvocc_first_committer_wins() {
        let mut e = Eng::new(Cc::MvoccLite, Gc::Off, Scheme::O2N, 2, 2, true);
        e.begin(0);
        e.begin(1);
        e.write(0, 1, 3, 10).unwrap();
        e.write(1, 1, 3, 20).unwrap();
        assert!(e.commit(0).is_ok());
        assert!(e.commit(1).is_err(), "the second writer of key 1 loses");
        e.begin(0);
        assert_eq!(e.read(0, 1).unwrap()[3], 10);
    }

    #[test]
    fn mvto_refuses_a_write_under_a_younger_read() {
        let mut e = Eng::new(Cc::Mvto, Gc::Off, Scheme::N2O, 1, 2, true);
        e.begin(0); // older
        e.begin(1); // younger
        e.read(1, 0).unwrap();
        assert!(
            e.write(0, 0, 2, 5).is_err(),
            "the younger reader already saw the newest version"
        );
        e.abort(0);
        assert!(e.write(1, 0, 2, 5).is_ok());
    }

    #[test]
    fn the_watermark_is_the_oldest_active_snapshot() {
        let mut e = Eng::new(Cc::MvoccLite, Gc::Off, Scheme::Delta, 1, 2, true);
        e.begin(0);
        e.begin(1);
        e.write(1, 0, 1, 1).unwrap();
        e.commit(1).unwrap();
        assert_eq!(e.watermark(), 0, "slot 0 still reads snapshot 0");
        e.commit(0).unwrap();
        assert_eq!(
            e.watermark(),
            2,
            "nobody active: the clock (the read-only commit took timestamp 2)"
        );
    }
}
