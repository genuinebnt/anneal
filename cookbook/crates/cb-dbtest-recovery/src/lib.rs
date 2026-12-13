//! RECIPE 4206 (database testing): testing crash recovery: what a database promises after the power fails, and how to check it.
//! LEVEL: advanced
//! Use in: any write-ahead log, checkpoint, backup or restore code. The questions an interviewer asks about ARIES, as tests.
//!
//! WHAT: recovery code runs rarely and under the worst conditions, so it is the code most likely to be wrong and the hardest to
//! test by waiting. Five properties, each a test:
//! 1. ORACLE: the recovered state equals "replay the durable log from nothing". Durable means flushed before the crash.
//! 2. WAL RULE: no page on disk carries a change the durable log does not contain. Violate it and recovery cannot undo or redo.
//! 3. IDEMPOTENCE: recovery may crash and run again, at any point, and must end in the same state. Redo that is not idempotent
//!    corrupts data the second time it runs.
//! 4. FAIL-STOP: when recovery cannot succeed it must say so, never return a wrong state silently.
//! 5. REPEATED CRASHES: crash, recover, work, crash again, thousands of times: the chaos loop that RocksDB and others run in CI.
//!
//! HOW: `Driver` runs a random workload on the engine of `cb-full-page-writes-pitr` while recording, outside the engine, every
//! change it made (the oracle must not trust the engine's own log). `oracle` replays that record up to an LSN.
//!
//! VERIFIED: `cargo test --release -p cb-dbtest-recovery`.
//!
//! Read: https://web.stanford.edu/class/cs345d-01/rl/aries.pdf (ARIES), https://www.postgresql.org/docs/current/wal-reliability.html
//! and https://github.com/facebook/rocksdb/wiki/Stress-test (the crash test; from memory, UNVERIFIED)

use dbtest_kit::Rng;
use full_page_writes_pitr::engine::Db;
use full_page_writes_pitr::page::{Op, SLOTS};

#[derive(Clone, Copy, Debug)]
pub struct Logged {
    pub lsn: u64,
    pub page: usize,
    pub slot: usize,
    pub op: Op,
}

pub type State = Vec<[u64; SLOTS]>;

pub fn pool_state(db: &Db) -> State {
    db.pool.iter().map(|p| std::array::from_fn(|i| p.slot(i))).collect()
}

/// Replay every recorded change with LSN at most `upto`, from empty pages. Independent of the engine, its pages and its log.
pub fn oracle(pages: usize, ops: &[Logged], upto: u64) -> State {
    let mut s = vec![[0u64; SLOTS]; pages];
    for o in ops.iter().filter(|o| o.lsn <= upto) {
        let x = &mut s[o.page][o.slot];
        *x = match o.op {
            Op::Set(v) => v,
            Op::Add(d) => x.wrapping_add(d),
        };
    }
    s
}

/// A workload runner that remembers what it did.
pub struct Driver {
    pub db: Db,
    pub ops: Vec<Logged>,
    pub pages: usize,
    pub rng: Rng,
}

impl Driver {
    pub fn new(db: Db, seed: u64) -> Driver {
        let pages = db.pool.len();
        Driver { db, ops: vec![], pages, rng: Rng::new(seed) }
    }
    pub fn change(&mut self, xid: u32, page: usize, slot: usize, op: Op) -> u64 {
        let lsn = self.db.write(xid, page, slot, op);
        self.ops.push(Logged { lsn, page, slot, op });
        lsn
    }
    fn random_change(&mut self, xid: u32) {
        let (page, slot) = (self.rng.below(self.pages as u64) as usize, self.rng.below(SLOTS as u64) as usize);
        let op = if self.rng.chance(30) { Op::Set(self.rng.below(1000)) } else { Op::Add(1 + self.rng.below(50)) };
        self.change(xid, page, slot, op);
    }
    /// One transaction of one to three changes, committed (the log is flushed up to its commit).
    pub fn txn(&mut self) {
        let xid = self.db.begin();
        for _ in 0..1 + self.rng.below(3) {
            self.random_change(xid);
        }
        self.db.commit(xid);
    }
    /// Changes logged and applied in memory, never committed: their log records may or may not be flushed by a later commit.
    pub fn open_txn(&mut self) {
        let xid = self.db.begin();
        for _ in 0..1 + self.rng.below(3) {
            self.random_change(xid);
        }
    }
    /// After a crash the log's tail was lost; its LSNs will be reused. Forget the changes that did not survive.
    pub fn forget_after(&mut self, lsn: u64) {
        self.ops.retain(|o| o.lsn <= lsn);
    }
}
