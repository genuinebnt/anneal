//! RECIPE 4202 (database testing): testing indexes: B+trees, copy-on-write trees and compressed bitmaps.
//! LEVEL: advanced
//! Use in: proving an ordered index keeps its keys sorted, balanced and findable through splits, merges, crashes and readers.
//!
//! WHAT: an index has three kinds of promise. Answers: `get` and `range` equal a sorted map. Structure: every node is sorted,
//! within its fill bounds, every leaf is at one depth, and every separator bounds its children. Cost: the height is
//! logarithmic. A test that checks only answers passes a tree that has become a linked list; a test that checks only
//! structure passes a tree that lost a key. Check both after every operation.
//!
//! HOW: `tests/` runs five shapes. This file has the operation type shared by the B+tree model test and the helper that
//! applies a workload to the disk tree and to a `BTreeMap`.
//!
//! VERIFIED: `cargo test --release -p cb-dbtest-indexes`.
//!
//! Read: https://www.postgresql.org/docs/current/amcheck.html (PostgreSQL amcheck: the B-tree invariant checker, the real
//! thing `BTree::check` imitates) and https://www.sqlite.org/testing.html (SQLite: a model-based fuzzer for the b-tree)

use dbtest_kit::{Op, Rng};
use disk_btree_on_buffer_pool::{BTree, MemStorage, Params};
use std::collections::BTreeMap;
use std::sync::Arc;

#[derive(Clone, Debug)]
pub enum IxOp {
    Insert(u64, u64),
    Remove(u64),
    Get(u64),
    Range(u64, u64),
}

impl Op for IxOp {
    fn generate(rng: &mut Rng, _step: usize) -> IxOp {
        // 40 keys and leaves of 3: a handful of operations already split, merge and change the root
        match rng.below(10) {
            0..=4 => IxOp::Insert(rng.below(40), rng.below(1000)),
            5..=7 => IxOp::Remove(rng.below(40)),
            8 => IxOp::Get(rng.below(45)),
            _ => IxOp::Range(rng.below(40), rng.below(45)),
        }
    }
}

pub fn small_tree() -> (Arc<MemStorage>, BTree) {
    let st = Arc::new(MemStorage::new());
    // frames must exceed height x pins per descent, or the pool runs dry
    let t = BTree::open(st.clone(), 64, Params::new(3, 3));
    (st, t)
}

/// Apply a workload to a B+tree and a map. After every operation: answers equal, and `check` (every structural invariant) passes.
pub fn run_btree(ops: &[IxOp]) -> Result<(), String> {
    let (_st, t) = small_tree();
    let mut model: BTreeMap<u64, u64> = BTreeMap::new();
    for (i, op) in ops.iter().enumerate() {
        match op {
            IxOp::Insert(k, v) => {
                let (a, b) = (t.insert(*k, *v), model.insert(*k, *v));
                if a != b {
                    return Err(format!("step {i}: insert({k}) returned {a:?}, model {b:?}"));
                }
            }
            IxOp::Remove(k) => {
                let (a, b) = (t.remove(*k), model.remove(k));
                if a != b {
                    return Err(format!("step {i}: remove({k}) returned {a:?}, model {b:?}"));
                }
            }
            IxOp::Get(k) => {
                if t.get(*k) != model.get(k).copied() {
                    return Err(format!("step {i}: get({k}) = {:?}, model {:?}", t.get(*k), model.get(k)));
                }
            }
            IxOp::Range(a, b) => {
                let got: Vec<_> = t.range(*a, Some(*b)).collect();
                let want: Vec<_> = if a < b { model.range(*a..*b).map(|(k, v)| (*k, *v)).collect() } else { Vec::new() };
                if got != want {
                    return Err(format!("step {i}: range({a},{b}) = {got:?}, model {want:?}"));
                }
            }
        }
        let shape = t.check().map_err(|e| format!("step {i} after {op:?}: invariant broken: {e}"))?;
        if shape.entries != model.len() {
            return Err(format!("step {i}: tree counts {} entries, model {}", shape.entries, model.len()));
        }
    }
    let all = t.to_vec();
    let want: Vec<_> = model.into_iter().collect();
    if all != want {
        return Err("final full scan differs".into());
    }
    Ok(())
}
