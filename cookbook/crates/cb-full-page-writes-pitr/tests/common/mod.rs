#![allow(dead_code)]
use full_page_writes_pitr::engine::Db;
use full_page_writes_pitr::page::{Op, Page, SLOTS};

pub struct Rng(pub u64);
impl Rng {
    pub fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    pub fn below(&mut self, n: u64) -> u64 {
        self.next() % n.max(1)
    }
}

/// What the test knows about every change it made: the oracle replays these, never the engine's own log.
#[derive(Clone, Copy, Debug)]
pub struct Logged {
    pub lsn: u64,
    pub xid: u32,
    pub page: usize,
    pub slot: usize,
    pub op: Op,
}

pub type State = Vec<[u64; SLOTS]>;

pub fn data_of(p: &Page) -> [u64; SLOTS] {
    let mut d = [0; SLOTS];
    for (i, x) in d.iter_mut().enumerate() {
        *x = p.slot(i);
    }
    d
}

pub fn pool_state(db: &Db) -> State {
    db.pool.iter().map(data_of).collect()
}

/// Apply, in LSN order, every logged change with LSN at most `upto`.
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

pub struct Driver {
    pub db: Db,
    pub ops: Vec<Logged>,
    pub pages: usize,
}

impl Driver {
    pub fn new(db: Db) -> Driver {
        let pages = db.pool.len();
        Driver { db, ops: vec![], pages }
    }
    pub fn change(&mut self, xid: u32, page: usize, slot: usize, op: Op) -> u64 {
        let lsn = self.db.write(xid, page, slot, op);
        self.ops.push(Logged { lsn, xid, page, slot, op });
        lsn
    }
    /// One transaction of one to three changes, committed. Returns (xid, commit lsn).
    pub fn txn(&mut self, r: &mut Rng) -> (u32, u64) {
        let xid = self.db.begin();
        for _ in 0..1 + r.below(3) {
            let (page, slot) = (r.below(self.pages as u64) as usize, r.below(SLOTS as u64) as usize);
            let op = if r.below(3) == 0 { Op::Set(r.below(1000)) } else { Op::Add(1 + r.below(50)) };
            self.change(xid, page, slot, op);
        }
        (xid, self.db.commit(xid))
    }
    /// Changes that are logged in memory and applied to the buffered pages but not committed, so the log is not flushed for them.
    pub fn open_txn(&mut self, r: &mut Rng) {
        let xid = self.db.begin();
        for _ in 0..1 + r.below(3) {
            let (page, slot) = (r.below(self.pages as u64) as usize, r.below(SLOTS as u64) as usize);
            self.change(xid, page, slot, Op::Add(1 + r.below(50)));
        }
    }
    /// After a crash the log's tail was lost: forget the changes that did not survive. Their LSNs will be reused.
    pub fn forget_after(&mut self, lsn: u64) {
        self.ops.retain(|o| o.lsn <= lsn);
    }
}
