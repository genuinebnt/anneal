//! A multi-version store with three isolation levels, driven one call at a time (so a test chooses the interleaving).
//!
//! * READ COMMITTED: every read sees the latest committed list; appends are buffered and applied at commit.
//! * SNAPSHOT (SI): reads see the versions committed before `begin`; two concurrent transactions that append to the same key
//!   conflict and the later one aborts at once ("first updater wins"; PostgreSQL waits instead of aborting at once).
//! * SERIALIZABLE (SSI): SI plus the Cahill/Ports-Grittner machinery. Every READ-WRITE ANTIDEPENDENCY `R -rw-> W` between
//!   concurrent transactions (R read something that W wrote, or will write, and R did not see W's version) is recorded:
//!   when R reads a key that has a newer committed version or an uncommitted write, when R scans a range (so inserts into the
//!   range count: phantoms), and when W writes a key some concurrent R already read ("SIREAD lock"). SI alone only ever
//!   produces cycles that contain TWO CONSECUTIVE rw edges `T1 -rw-> T2 -rw-> T3` (T2 is the PIVOT) where T3 commits first
//!   (Fekete et al., 2005). SSI aborts a transaction in any such "dangerous structure": the pivot if it is still active,
//!   else T1. It may abort when no cycle exists (a false positive), never the other way round.

use std::collections::{BTreeMap, BTreeSet};

use crate::history::{Key, Op, TxId, TxnRecord, Val};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Mode {
    ReadCommitted,
    Snapshot,
    Serializable,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Abort {
    /// Another transaction wrote this key since our snapshot, or holds an uncommitted write on it.
    WriteConflict,
    /// SSI found a dangerous structure `T1 -rw-> pivot -rw-> T3` and chose this transaction as the victim.
    Dangerous { pivot: TxId },
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Status {
    Active,
    Committed,
    Aborted,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Stats {
    pub committed: usize,
    pub write_conflicts: usize,
    pub ssi_aborts: usize,
}

struct Version {
    cts: u64,
    writer: TxId,
    list: Vec<Val>,
}

struct Txn {
    status: Status,
    start: u64,
    /// Set at commit (provisionally while committing), so a committing transaction orders before every active one.
    cts: Option<u64>,
    ops: Vec<Op>,
    writes: BTreeMap<Key, Vec<Val>>,
    reads: BTreeSet<Key>,
    ranges: Vec<(Key, Key)>,
    cause: Option<Abort>,
}

pub struct Db {
    mode: Mode,
    clock: u64,
    versions: BTreeMap<Key, Vec<Version>>,
    txns: Vec<Txn>,
    write_lock: BTreeMap<Key, TxId>,
    /// `(r, w)`: r read what w wrote (or will write) without seeing it.
    rw: BTreeSet<(TxId, TxId)>,
    pub stats: Stats,
}

impl Db {
    pub fn new(mode: Mode) -> Db {
        Db { mode, clock: 0, versions: BTreeMap::new(), txns: Vec::new(), write_lock: BTreeMap::new(), rw: BTreeSet::new(), stats: Stats::default() }
    }

    pub fn begin(&mut self) -> TxId {
        self.txns.push(Txn {
            status: Status::Active,
            start: self.clock,
            cts: None,
            ops: vec![],
            writes: BTreeMap::new(),
            reads: BTreeSet::new(),
            ranges: vec![],
            cause: None,
        });
        self.txns.len() - 1
    }

    pub fn status(&self, t: TxId) -> Status {
        self.txns[t].status
    }

    /// The edges `(reader, writer)` recorded so far between transactions that did not abort.
    pub fn rw_edges(&self) -> Vec<(TxId, TxId)> {
        self.rw.iter().copied().filter(|&(a, b)| self.alive(a) && self.alive(b)).collect()
    }

    fn alive(&self, t: TxId) -> bool {
        self.txns[t].status != Status::Aborted
    }

    fn live(&self, t: TxId) -> Result<(), Abort> {
        match self.txns[t].status {
            Status::Active => Ok(()),
            Status::Aborted => Err(self.txns[t].cause.clone().unwrap_or(Abort::WriteConflict)),
            Status::Committed => panic!("transaction {t} already committed"),
        }
    }

    fn latest(&self, k: Key) -> Vec<Val> {
        self.versions.get(&k).and_then(|v| v.last()).map(|v| v.list.clone()).unwrap_or_default()
    }

    /// What `t` sees for `k`: its snapshot (or the latest commit, under READ COMMITTED) plus its own appends.
    fn visible(&self, t: TxId, k: Key) -> Vec<Val> {
        let tx = &self.txns[t];
        let mut list = if self.mode == Mode::ReadCommitted {
            self.latest(k)
        } else {
            self.versions.get(&k).and_then(|vs| vs.iter().rev().find(|v| v.cts <= tx.start)).map(|v| v.list.clone()).unwrap_or_default()
        };
        if let Some(own) = tx.writes.get(&k) {
            list.extend(own);
        }
        list
    }

    /// `t` read `k` without seeing every write to it: edge to each newer committed writer and each active writer.
    fn read_edges(&mut self, t: TxId, k: Key) {
        let start = self.txns[t].start;
        let mut to: Vec<TxId> = self.versions.get(&k).map(|vs| vs.iter().filter(|v| v.cts > start).map(|v| v.writer).collect()).unwrap_or_default();
        to.extend((0..self.txns.len()).filter(|&u| u != t && self.txns[u].status == Status::Active && self.txns[u].writes.contains_key(&k)));
        for w in to {
            if w != t {
                self.rw.insert((t, w));
            }
        }
    }

    pub fn read(&mut self, t: TxId, k: Key) -> Result<Vec<Val>, Abort> {
        self.live(t)?;
        let list = self.visible(t, k);
        self.txns[t].ops.push(Op::Read(k, list.clone()));
        if self.mode == Mode::Serializable {
            self.txns[t].reads.insert(k);
            self.read_edges(t, k);
            self.resolve(t)?;
        }
        Ok(list)
    }

    /// Read every key in `lo..hi`, including the empty ones. Under SSI the range itself is remembered, so a later insert into
    /// it by a concurrent transaction is caught (a phantom).
    pub fn scan(&mut self, t: TxId, lo: Key, hi: Key) -> Result<Vec<(Key, Vec<Val>)>, Abort> {
        self.live(t)?;
        let mut out = Vec::new();
        for k in lo..hi {
            let list = self.visible(t, k);
            self.txns[t].ops.push(Op::Read(k, list.clone()));
            out.push((k, list));
            if self.mode == Mode::Serializable {
                self.read_edges(t, k);
            }
        }
        if self.mode == Mode::Serializable {
            self.txns[t].ranges.push((lo, hi));
            self.resolve(t)?;
        }
        Ok(out)
    }

    pub fn append(&mut self, t: TxId, k: Key, v: Val) -> Result<(), Abort> {
        self.live(t)?;
        if self.mode != Mode::ReadCommitted {
            let held = self.write_lock.get(&k).is_some_and(|&o| o != t && self.txns[o].status == Status::Active);
            let newer = self.versions.get(&k).is_some_and(|vs| vs.last().is_some_and(|v| v.cts > self.txns[t].start));
            if held || newer {
                self.stats.write_conflicts += 1;
                self.fail(t, Abort::WriteConflict);
                return Err(Abort::WriteConflict);
            }
            self.write_lock.insert(k, t);
        }
        self.txns[t].writes.entry(k).or_default().push(v);
        self.txns[t].ops.push(Op::Append(k, v));
        if self.mode == Mode::Serializable {
            let start = self.txns[t].start;
            for r in 0..self.txns.len() {
                let tx = &self.txns[r];
                let read_it = tx.reads.contains(&k) || tx.ranges.iter().any(|&(lo, hi)| lo <= k && k < hi);
                let concurrent = tx.status == Status::Active || tx.cts.is_some_and(|c| c > start);
                if r != t && tx.status != Status::Aborted && read_it && concurrent {
                    self.rw.insert((r, t));
                }
            }
            self.resolve(t)?;
        }
        Ok(())
    }

    pub fn commit(&mut self, t: TxId) -> Result<u64, Abort> {
        self.live(t)?;
        let cts = self.clock + 1;
        self.txns[t].cts = Some(cts);
        if self.mode == Mode::Serializable
            && let Err(e) = self.resolve(t)
        {
            self.txns[t].cts = None;
            return Err(e);
        }
        self.clock = cts;
        let writes = std::mem::take(&mut self.txns[t].writes);
        for (k, add) in writes {
            let mut list = self.latest(k);
            list.extend(add);
            self.versions.entry(k).or_default().push(Version { cts, writer: t, list });
        }
        self.txns[t].status = Status::Committed;
        self.write_lock.retain(|_, &mut o| o != t);
        self.stats.committed += 1;
        Ok(cts)
    }

    pub fn abort(&mut self, t: TxId) {
        if self.txns[t].status == Status::Active {
            self.fail(t, Abort::WriteConflict);
        }
    }

    fn fail(&mut self, t: TxId, why: Abort) {
        self.txns[t].status = Status::Aborted;
        self.txns[t].cause = Some(why);
        self.txns[t].cts = None;
        self.write_lock.retain(|_, &mut o| o != t);
    }

    /// Find dangerous structures `a -rw-> b -rw-> c` where `c` commits (or is committing) before both `b` and `a`, and abort a
    /// victim for each. Returns `Err` if the victim is `trigger`, the transaction whose call is in progress.
    fn resolve(&mut self, trigger: TxId) -> Result<(), Abort> {
        loop {
            let order = |s: &Db, x: TxId| s.txns[x].cts.unwrap_or(u64::MAX);
            let mut found = None;
            'search: for &(a, b) in &self.rw {
                if !self.alive(a) || !self.alive(b) {
                    continue;
                }
                for &(_, c) in self.rw.range((b, 0)..=(b, usize::MAX)) {
                    if !self.alive(c) {
                        continue;
                    }
                    let Some(cc) = self.txns[c].cts else { continue };
                    if cc < order(self, b) && (a == c || cc < order(self, a)) {
                        found = Some((a, b, c));
                        break 'search;
                    }
                }
            }
            let Some((a, b, c)) = found else { return Ok(()) };
            let victim = [b, a, c]
                .into_iter()
                .find(|&x| self.txns[x].status == Status::Active)
                .expect("a dangerous structure of three committed transactions should have been prevented earlier");
            self.stats.ssi_aborts += 1;
            self.fail(victim, Abort::Dangerous { pivot: b });
            if victim == trigger {
                return Err(Abort::Dangerous { pivot: b });
            }
        }
    }

    /// Everything that finished (committed or aborted), for the checker. Call when no transaction is active.
    pub fn history(&self) -> Vec<TxnRecord> {
        self.txns
            .iter()
            .enumerate()
            .map(|(id, t)| {
                assert_ne!(t.status, Status::Active, "history() with transaction {id} still active");
                TxnRecord { id, ok: t.status == Status::Committed, ops: t.ops.clone() }
            })
            .collect()
    }
}
