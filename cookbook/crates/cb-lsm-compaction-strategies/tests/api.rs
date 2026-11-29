//! The public API, used the way a reader would use it: pick a policy, write, read, compact.

use lsm_compaction_strategies::{FilterMode, M, Policy, Tree, monkey_bits_per_key};

#[test]
fn a_tree_reads_its_own_writes_under_every_policy() {
    for policy in [Policy::Leveled, Policy::SizeTiered, Policy::Lazy] {
        let mut t = Tree::new(policy);
        for k in 0..5 * M as u64 {
            t.put(2 * k);
        }
        t.delete(0);
        assert_eq!(t.get(0), None, "{policy:?}: deleted");
        assert!(t.get(2).is_some(), "{policy:?}: present");
        assert_eq!(t.get(1), None, "{policy:?}: never written");
        assert_eq!(
            t.scan(0, 10, false).len(),
            5,
            "{policy:?}: keys 2, 4, 6, 8, 10"
        );
    }
}

#[test]
fn filters_can_be_rebuilt_with_the_same_memory() {
    let mut t = Tree::new(Policy::Lazy);
    for k in 0..20 * M as u64 {
        t.put(2 * (k % 3000));
    }
    t.apply_filters(FilterMode::Uniform(5.0));
    let uniform = t.filter_bits();
    t.apply_filters(FilterMode::Monkey(5.0));
    assert!(t.filter_bits() as f64 <= uniform as f64 * 1.05);
    t.apply_filters(FilterMode::None);
    assert_eq!(t.filter_bits(), 0);
}

#[test]
fn monkey_gives_small_runs_more_bits() {
    let bpk = monkey_bits_per_key(&[100, 10_000], 5.0 * 10_100.0);
    assert!(bpk[0] > bpk[1]);
}

#[test]
fn a_major_compaction_makes_space_amplification_one() {
    let mut t = Tree::new(Policy::SizeTiered);
    for k in 0..10 * M as u64 + 5 {
        t.put(2 * (k % 500));
    }
    t.flush(); // the 5 writes still in the memtable (flush expects a non-empty memtable)
    t.major_compact();
    assert_eq!(
        (t.run_count(), t.total_entries(), t.tombstones()),
        (1, 500, 0)
    );
}
