//! A deterministic workload: a few clients, each running one transaction at a time, stepped in a seeded random order so the
//! interleavings (and therefore the anomalies) replay exactly from the seed.

use crate::engine::{Db, Mode, Stats};
use crate::history::{Key, TxnRecord};

pub struct Rng(pub u64);

impl Rng {
    pub fn next_u64(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    pub fn below(&mut self, n: u64) -> u64 {
        self.next_u64() % n
    }
}

#[derive(Clone, Copy)]
pub struct Workload {
    pub keys: u64,
    pub txns: usize,
    pub clients: usize,
    pub max_ops: usize,
    /// Percent of operations that are range scans.
    pub scan_pct: u64,
}

enum Step {
    Read(Key),
    Append(Key),
    Scan(Key, Key),
}

struct Client {
    tx: usize,
    plan: Vec<Step>,
    at: usize,
}

/// Run the workload, then one last transaction that reads every key (so every committed append is observed).
pub fn run(mode: Mode, seed: u64, w: &Workload) -> (Vec<TxnRecord>, Stats) {
    let mut rng = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
    let mut db = Db::new(mode);
    let mut clients: Vec<Option<Client>> = (0..w.clients).map(|_| None).collect();
    let (mut started, mut next_val) = (0, 1u64);
    while started < w.txns || clients.iter().any(Option::is_some) {
        let c = rng.below(w.clients as u64) as usize;
        let Some(cl) = clients[c].as_mut() else {
            if started < w.txns {
                started += 1;
                let n = 2 + rng.below(w.max_ops as u64 - 1) as usize;
                let plan = (0..n)
                    .map(|_| {
                        let k = rng.below(w.keys);
                        match rng.below(100) {
                            x if x < w.scan_pct => Step::Scan(k, (k + 1 + rng.below(3)).min(w.keys)),
                            x if x < w.scan_pct + (100 - w.scan_pct) / 2 => Step::Read(k),
                            _ => Step::Append(k),
                        }
                    })
                    .collect();
                clients[c] = Some(Client { tx: db.begin(), plan, at: 0 });
            }
            continue;
        };
        let tx = cl.tx;
        let result = if cl.at == cl.plan.len() {
            db.commit(tx).map(|_| ())
        } else {
            let step = &cl.plan[cl.at];
            cl.at += 1;
            match *step {
                Step::Read(k) => db.read(tx, k).map(|_| ()),
                Step::Scan(lo, hi) => db.scan(tx, lo, hi).map(|_| ()),
                Step::Append(k) => {
                    next_val += 1;
                    db.append(tx, k, next_val)
                }
            }
        };
        if result.is_err() || db.status(tx) != crate::engine::Status::Active {
            clients[c] = None;
        }
    }
    let last = db.begin();
    for k in 0..w.keys {
        db.read(last, k).unwrap();
    }
    db.commit(last).unwrap();
    (db.history(), db.stats)
}
