//! The workload both pools run: skewed point reads and updates plus range scans, each compared with a `BTreeMap`
//! oracle, and the check that a flushed disk holds exactly the oracle.

use std::collections::BTreeMap;

use crate::Rng;
use crate::swizzling::node::{Disk, Node, Target};
use crate::swizzling::tree::{Pool, get, scan, update};

/// 90% of point operations go to 10% of the key range.
fn skewed_key(rng: &mut Rng, n: u64) -> u64 {
    let i = if rng.pm(900) {
        rng.below(n / 10) + n / 3
    } else {
        rng.below(n)
    };
    i * 2 + rng.pm(50) as u64 // 5% odd keys: not present
}

pub(crate) fn tree_workload(
    p: &mut dyn Pool,
    oracle: &mut BTreeMap<u64, u64>,
    n: u64,
    ops: u64,
    seed: u64,
    mut check: impl FnMut(&mut dyn Pool, u64),
) {
    let mut rng = Rng::new(seed);
    for op in 0..ops {
        match rng.below(100) {
            0..=74 => {
                let k = skewed_key(&mut rng, n);
                assert_eq!(get(p, k), oracle.get(&k).copied(), "op {op}: get({k})");
            }
            75..=97 => {
                let k = skewed_key(&mut rng, n);
                let v = rng.next();
                let hit = update(p, k, v);
                assert_eq!(hit, oracle.contains_key(&k));
                if hit {
                    oracle.insert(k, v);
                }
            }
            _ => {
                let from = rng.below(2 * n);
                let limit = 1 + rng.below(100) as usize;
                let want: Vec<(u64, u64)> = oracle
                    .range(from..)
                    .take(limit)
                    .map(|(a, b)| (*a, *b))
                    .collect();
                assert_eq!(scan(p, from, limit), want, "op {op}: scan({from}, {limit})");
            }
        }
        check(p, op);
    }
}
/// After a flush the DISK alone must contain exactly the oracle (no lost write-back, no swizzled swip).
pub(crate) fn check_disk(d: &Disk, root: u64, oracle: &BTreeMap<u64, u64>) {
    let mut got = vec![];
    let mut stack = vec![root];
    while let Some(pid) = stack.pop() {
        match &d.pages[pid as usize] {
            Node::Leaf { keys, vals } => got.extend(keys.iter().copied().zip(vals.iter().copied())),
            Node::Inner { children, .. } => {
                stack.extend(children.iter().rev().map(|c| match c.get() {
                    Target::Page(p) => p,
                    Target::Frame(_) => panic!("swizzled swip on disk"),
                }))
            }
        }
    }
    assert!(
        got.into_iter().eq(oracle.iter().map(|(a, b)| (*a, *b))),
        "disk image differs from the oracle after flush"
    );
}
pub(crate) fn initial_oracle(n: u64) -> BTreeMap<u64, u64> {
    (0..n).map(|i| (i * 2, i * 10)).collect()
}
