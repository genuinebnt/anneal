//! The seeded workloads and the harness: a `BTreeMap` model every get and every flush is checked against, the
//! amplification report of one run, and the read costs measured on the final tree.

use std::collections::{BTreeMap, HashMap};

use crate::tree::{Policy, Tree};
use crate::{KEYS, Rng};

#[derive(Clone, Copy)]
pub(crate) struct Workload {
    pub(crate) name: &'static str,
    zipf: bool,
    pub(crate) put_pct: usize,
    pub(crate) del_pct: usize, // remainder are gets
}
pub(crate) const WORKLOADS: [Workload; 4] = [
    Workload {
        name: "zipf write-heavy",
        zipf: true,
        put_pct: 88,
        del_pct: 7,
    },
    Workload {
        name: "uniform write-heavy",
        zipf: false,
        put_pct: 88,
        del_pct: 7,
    },
    Workload {
        name: "zipf read-heavy",
        zipf: true,
        put_pct: 12,
        del_pct: 3,
    },
    Workload {
        name: "uniform read-heavy",
        zipf: false,
        put_pct: 12,
        del_pct: 3,
    },
];

struct KeyGen {
    cdf: Vec<f64>,
    zipf: bool,
}
impl KeyGen {
    fn new(zipf: bool) -> KeyGen {
        let w: Vec<f64> = (1..=KEYS).map(|r| 1.0 / (r as f64).powf(0.99)).collect();
        let total: f64 = w.iter().sum();
        let mut acc = 0.0;
        KeyGen {
            cdf: w
                .iter()
                .map(|x| {
                    acc += x / total;
                    acc
                })
                .collect(),
            zipf,
        }
    }
    fn next(&self, rng: &mut Rng) -> u64 {
        let rank = if self.zipf {
            let u = rng.unit();
            self.cdf.partition_point(|&c| c < u).min(KEYS - 1)
        } else {
            rng.below(KEYS)
        };
        2 * ((rank * 7919) % KEYS) as u64 // scatter hot ranks over the key space; only even keys are ever written
    }
}

pub(crate) struct Model {
    pub(crate) live: BTreeMap<u64, u64>,
    last_seq: HashMap<u64, u64>,
}

/// Checks the tree against the model. Exact for every policy except FIFO, which may only forget (never invent or resurrect).
pub(crate) fn verify(tree: &mut Tree, model: &Model, with_scan: bool) {
    let fifo = matches!(tree.policy, Policy::Fifo { .. });
    for r in 0..KEYS as u64 {
        for k in [2 * r, 2 * r + 1] {
            let (got, want) = (tree.peek(k), model.live.get(&k).copied());
            if got == want {
                continue;
            }
            let forgotten =
                got.is_none() && model.last_seq.get(&k).is_some_and(|&s| s <= tree.cutoff);
            assert!(
                fifo && forgotten,
                "{:?}: key {k}: got {got:?}, model {want:?}",
                tree.policy
            );
        }
    }
    if with_scan && !fifo {
        let (lo, hi) = (300, 900);
        let want: Vec<(u64, u64)> = model.live.range(lo..=hi).map(|(&k, &v)| (k, v)).collect();
        assert_eq!(
            tree.scan(lo, hi, false),
            want,
            "{:?}: scan differs",
            tree.policy
        );
    }
}

/// One finished run: the final tree and its model, write amplification, space amplification at the end and at its
/// peak, and how many live keys a FIFO tree forgot.
pub struct Report {
    pub(crate) tree: Tree,
    pub(crate) model: Model,
    pub(crate) wa: f64,
    pub(crate) sa: f64,
    pub(crate) max_sa: f64,
    pub(crate) forgotten: usize,
}

fn space_amp(tree: &Tree, model: &Model) -> f64 {
    tree.total_entries() as f64 / model.live.len().max(1) as f64
}

pub(crate) fn run_workload(
    policy: Policy,
    w: Workload,
    ops: usize,
    verify_every: u64,
    seed: u64,
) -> Report {
    let mut tree = Tree::new(policy);
    let mut model = Model {
        live: BTreeMap::new(),
        last_seq: HashMap::new(),
    };
    let (mut rng, kg) = (Rng(seed), KeyGen::new(w.zipf));
    let (mut max_sa, mut verified) = (0.0f64, 0u64);
    let fifo = matches!(policy, Policy::Fifo { .. });
    for _ in 0..ops {
        let k = kg.next(&mut rng);
        let r = rng.below(100);
        if r < w.put_pct || r < w.put_pct + w.del_pct {
            let put = r < w.put_pct;
            let flushed = tree.write(k, put);
            model.last_seq.insert(k, tree.seq);
            if put {
                model.live.insert(k, tree.seq);
            } else {
                model.live.remove(&k);
            }
            if flushed {
                tree.check_invariants();
                if tree.flushes.is_multiple_of(verify_every) {
                    verify(&mut tree, &model, true);
                    verified += 1;
                }
                if tree.flushes.is_multiple_of(8) && model.live.len() > 100 {
                    max_sa = max_sa.max(space_amp(&tree, &model));
                }
            }
        } else {
            let got = tree.get(k);
            let want = model.live.get(&k).copied();
            let forgotten =
                fifo && got.is_none() && model.last_seq.get(&k).is_some_and(|&s| s <= tree.cutoff);
            assert!(
                got == want || forgotten,
                "{policy:?}: get({k}) = {got:?}, model {want:?}"
            );
        }
    }
    verify(&mut tree, &model, true);
    assert!(verified > 0);
    let forgotten = model
        .live
        .iter()
        .filter(|&(&k, _)| tree.peek(k).is_none())
        .count();
    let wa = (tree.st.flush_written + tree.st.compact_written) as f64 / tree.st.user_writes as f64;
    let sa = space_amp(&tree, &model);
    max_sa = max_sa.max(sa);
    Report {
        tree,
        model,
        wa,
        sa,
        max_sa,
        forgotten,
    }
}

/// Table reads per lookup of a present key and of an absent key, and runs visited per range scan.
#[derive(Default, Clone, Copy)]
pub struct ReadCost {
    pub(crate) hit_io: f64,
    pub(crate) miss_io: f64,
    pub(crate) scan_seeks: f64,
}

/// Point lookups for present keys, for guaranteed-absent odd keys, and 16-key range scans, on the final tree.
pub(crate) fn measure(tree: &mut Tree, model: &Model) -> ReadCost {
    let before = tree.st.clone();
    let live: Vec<u64> = model.live.keys().copied().collect();
    let mut rng = Rng(4242);
    let n = 2000;
    for _ in 0..n {
        let _ = tree.get(live[rng.below(live.len())]);
    }
    let hit = tree.st.table_reads - before.table_reads;
    let mid = tree.st.table_reads;
    for _ in 0..n {
        assert!(tree.get(2 * rng.below(KEYS) as u64 + 1).is_none());
    }
    let miss = tree.st.table_reads - mid;
    let s0 = tree.st.scan_seeks;
    for _ in 0..200 {
        let lo = 2 * rng.below(KEYS - 20) as u64;
        let _ = tree.scan(lo, lo + 32, true);
    }
    ReadCost {
        hit_io: hit as f64 / n as f64,
        miss_io: miss as f64 / n as f64,
        scan_seeks: (tree.st.scan_seeks - s0) as f64 / 200.0,
    }
}
