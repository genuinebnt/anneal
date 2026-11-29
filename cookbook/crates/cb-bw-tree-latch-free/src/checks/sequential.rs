//! The single-threaded checks: a differential test against `BTreeMap`, then the two worst schedules made deterministic
//! with the tree's test hooks (every optional consolidation loses; every splitter stops after step 1).

use std::collections::BTreeMap;
use std::sync::atomic::Ordering::*;

use crate::MAX_CHAIN;
use crate::chain::rec;
use crate::checks::Rng;
use crate::epoch::Ctx;
use crate::tree::BwTree;

/// 20 000 random operations against a `BTreeMap`, then a full leaf scan and a lookup of every key.
pub fn sequential_differential() {
    let mut t = BwTree::new();
    let mut ctx = Ctx::new(0);
    let mut oracle = BTreeMap::new();
    let mut rng = Rng(0xB77);
    for step in 0..20_000u64 {
        let k = rng.below(3000);
        match rng.below(100) {
            0..=44 => assert_eq!(t.upsert(&mut ctx, k, step), oracle.insert(k, step)),
            45..=69 => assert_eq!(t.remove(&mut ctx, k), oracle.remove(&k)),
            _ => assert_eq!(t.get(&mut ctx, k), oracle.get(&k).copied()),
        }
    }
    let (all, pages) = t.scan_all(&mut ctx);
    assert_eq!(
        all,
        oracle.iter().map(|(k, v)| (*k, *v)).collect::<Vec<_>>()
    );
    for (k, v) in &oracle {
        assert_eq!(t.get(&mut ctx, *k), Some(*v), "index routes every key");
    }
    assert!(t.height() >= 2 && pages > 10);
    t.report("sequential");
    t.assert_bounds();
    t.drain(&mut ctx);
    let (a, f) = t.shutdown();
    assert_eq!(a, f, "every record allocated was freed exactly once");
}

/// The worst schedule, made deterministic: EVERY optional consolidation loses. Only the MAX_CHAIN gate is left, and it
/// alone must keep chains and pages bounded. (Without the gate this builds one 20k-record chain.)
/// The worst schedule, made deterministic: every optional consolidation loses. The MAX_CHAIN gate alone must keep
/// chains and pages bounded.
pub fn starved_consolidators_stay_bounded() {
    let mut t = BwTree::with_test_hooks(true, false);
    let mut ctx = Ctx::new(0);
    let mut oracle = BTreeMap::new();
    let mut rng = Rng(0x57A2);
    for step in 0..20_000u64 {
        let k = rng.below(3000);
        match rng.below(100) {
            0..=59 => assert_eq!(t.upsert(&mut ctx, k, step), oracle.insert(k, step)),
            60..=79 => assert_eq!(t.remove(&mut ctx, k), oracle.remove(&k)),
            _ => assert_eq!(t.get(&mut ctx, k), oracle.get(&k).copied()),
        }
    }
    let (all, pages) = t.scan_all(&mut ctx);
    assert_eq!(all, oracle.into_iter().collect::<Vec<_>>());
    t.assert_bounds();
    assert_eq!(
        t.st.peak_chain.load(SeqCst),
        MAX_CHAIN as u64,
        "the gate was exercised"
    );
    assert!(
        t.st.forced_consolidations.load(SeqCst) > 0 && pages > 10,
        "pages still split"
    );
    t.report("starved consolidators");
    t.drain(&mut ctx);
    let (a, f) = t.shutdown();
    assert_eq!(a, f);
}

/// Splitters that stop after step 1. The root leaf splits into R | R2 and no new root appears; then R2 splits into R2 | R3.
/// A helper working on R2 now needs a parent level that does not exist yet: it must finish the ROOT's split first.
/// Splitters that stop after step 1; a helper must finish the root's split before its own.
pub fn stalled_splitter_is_helped() {
    let mut t = BwTree::with_test_hooks(false, true);
    let mut ctx = Ctx::new(0);
    let mut oracle = BTreeMap::new();
    let mut k = 0u64;
    // Increasing keys only ever write to the rightmost page, so nobody helps the pages that split.
    while t.st.leaf_splits.load(SeqCst) < 2 {
        t.upsert(&mut ctx, k * 10, k);
        oracle.insert(k * 10, k);
        k += 1;
    }
    assert_eq!(
        t.height(),
        1,
        "both splits are half done: still no new root"
    );
    let root = rec(t.table[t.root.load(SeqCst) as usize].load(SeqCst));
    let sep1 = root.high; // the lowest key of R2
    assert_eq!(t.upsert(&mut ctx, sep1 + 1, 7), oracle.insert(sep1 + 1, 7)); // lands in R2 and helps it
    assert!(t.st.root_helps.load(SeqCst) >= 1 && t.height() == 2);
    let mut rng = Rng(0x57A11);
    for step in 0..20_000u64 {
        let k = rng.below(5000);
        match rng.below(100) {
            0..=59 => assert_eq!(t.upsert(&mut ctx, k, step), oracle.insert(k, step)),
            60..=79 => assert_eq!(t.remove(&mut ctx, k), oracle.remove(&k)),
            _ => assert_eq!(t.get(&mut ctx, k), oracle.get(&k).copied()),
        }
    }
    let (all, _) = t.scan_all(&mut ctx);
    assert_eq!(all, oracle.into_iter().collect::<Vec<_>>());
    t.assert_bounds();
    t.report("stalled splitters");
    t.drain(&mut ctx);
    let (a, f) = t.shutdown();
    assert_eq!(a, f);
}
