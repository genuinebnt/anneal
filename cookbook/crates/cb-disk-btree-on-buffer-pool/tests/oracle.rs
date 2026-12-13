//! Differential tests: the tree against `BTreeMap` on random operations, with every invariant checked after every step.

use std::collections::BTreeMap;
use std::sync::Arc;

use disk_btree_on_buffer_pool::rng::Rng;
use disk_btree_on_buffer_pool::{BTree, MemStorage, Params};

fn tree(p: Params, frames: usize) -> (Arc<MemStorage>, BTree) {
    let st = Arc::new(MemStorage::new());
    (st.clone(), BTree::open(st, frames, p))
}

#[test]
fn random_operations_match_the_oracle_at_every_node_size() {
    for (i, &(l, n)) in [(3, 3), (4, 4), (5, 6), (7, 4), (14, 14)].iter().enumerate() {
        let (_st, t) = tree(Params::new(l, n), 12);
        let mut model = BTreeMap::new();
        let mut rng = Rng(0x9E37_79B9 + i as u64);
        let (mut deepest, mut merges_seen) = (0, 0);
        for step in 0..2500u64 {
            let key = rng.below(300);
            // Grow for the first half, then shrink, so both splits and merges run.
            let insert_bias = if step < 1200 { 7 } else { 3 };
            if rng.below(10) < insert_bias {
                assert_eq!(t.insert(key, step), model.insert(key, step), "insert {key}");
            } else {
                assert_eq!(t.remove(key), model.remove(&key), "remove {key}");
            }
            assert_eq!(t.get(key), model.get(&key).copied());
            let shape = t.check().unwrap_or_else(|e| panic!("params ({l},{n}) step {step}: {e}"));
            assert_eq!(shape.entries, model.len());
            if shape.free_pages > 0 {
                merges_seen += 1;
            }
            deepest = deepest.max(shape.height);
        }
        assert_eq!(t.to_vec(), model.into_iter().collect::<Vec<_>>());
        assert!(deepest >= if l <= 5 { 4 } else { 2 }, "params ({l},{n}) never got deep: {deepest}");
        assert!(merges_seen > 0, "params ({l},{n}) never freed a page");
    }
}

#[test]
fn ascending_descending_and_full_drain_leave_no_leaks() {
    for order in 0..3 {
        let (_st, t) = tree(Params::new(4, 4), 14);
        let keys: Vec<u64> = match order {
            0 => (0..400).collect(),
            1 => (0..400).rev().collect(),
            _ => {
                let mut r = Rng(5);
                let mut v: Vec<u64> = (0..400).collect();
                for i in (1..v.len()).rev() {
                    v.swap(i, r.below(i as u64 + 1) as usize);
                }
                v
            }
        };
        for &k in &keys {
            assert_eq!(t.insert(k, k + 1), None);
        }
        let full = t.check().unwrap();
        assert_eq!(full.entries, 400);
        assert!(full.height >= 5);
        for &k in keys.iter().rev() {
            assert_eq!(t.remove(k), Some(k + 1));
        }
        let empty = t.check().unwrap();
        assert_eq!((empty.entries, empty.height, empty.leaves), (0, 0, 0));
        assert_eq!(empty.free_pages as u64, empty.pages - 1, "every page but the meta page is free again");
        // The tree is reusable and recycles those pages rather than growing the file.
        for k in 0..100 {
            t.insert(k, k);
        }
        assert_eq!(t.check().unwrap().pages, empty.pages);
    }
}

#[test]
fn range_scans_match_btreemap_range() {
    let (_st, t) = tree(Params::new(4, 5), 12);
    let mut model = BTreeMap::new();
    let mut rng = Rng(77);
    for i in 0..600 {
        let k = rng.below(1000);
        t.insert(k, i);
        model.insert(k, i);
    }
    for _ in 0..300 {
        let a = rng.below(1100);
        let b = a + rng.below(300);
        let want: Vec<_> = model.range(a..b).map(|(k, v)| (*k, *v)).collect();
        assert_eq!(t.range(a, Some(b)).collect::<Vec<_>>(), want, "range {a}..{b}");
    }
    assert_eq!(t.range(0, None).count(), model.len());
    assert_eq!(t.range(u64::MAX, None).count(), 0);
    assert_eq!(t.range(0, None).last(), model.iter().next_back().map(|(k, v)| (*k, *v)));
}

#[test]
fn extreme_keys_and_overwrites() {
    let (_st, t) = tree(Params::new(3, 3), 12);
    for k in [0, 1, u64::MAX - 1, u64::MAX, 1 << 63] {
        assert_eq!(t.insert(k, k ^ 1), None);
    }
    assert_eq!(t.insert(u64::MAX, 9), Some(u64::MAX ^ 1));
    assert_eq!(t.get(u64::MAX), Some(9));
    assert_eq!(t.range(u64::MAX - 1, None).collect::<Vec<_>>(), vec![(u64::MAX - 1, u64::MAX), (u64::MAX, 9)]);
    assert_eq!(t.remove(7), None);
    t.check().unwrap();
}

#[test]
fn a_small_pool_really_evicts_and_nothing_stays_pinned() {
    let (st, t) = tree(Params::new(4, 4), 12);
    for k in 0..500 {
        t.insert(k, k);
    }
    let s = t.pool_stats();
    assert!(s.evictions > 100 && s.write_backs > 50, "{s:?}");
    assert!(st.page_writes() > 0 && st.page_reads() > 0);
    assert_eq!(t.check().unwrap().entries, 500);
}

#[test]
fn the_readme_walkthrough_is_what_the_tree_does() {
    let (_st, t) = tree(Params::new(3, 3), 8);
    for k in [10, 20, 30] {
        t.insert(k, k * 10);
    }
    assert_eq!(t.dump(), "  leaf  p1: [10=100 20=200 30=300] -> p0\n\n");
    t.insert(40, 400);
    assert_eq!(t.dump(), "  inner p3: keys [30] children [p1 p2]\n\n  leaf  p1: [10=100 20=200] -> p2\n  leaf  p2: [30=300 40=400] -> p0\n\n");
    for k in [50, 60, 70, 80] {
        t.insert(k, k * 10);
    }
    assert!(t.dump().starts_with("  inner p3: keys [30 50 70] children [p1 p2 p4 p5]\n"));
    t.remove(80);
    assert!(t.dump().contains("leaf  p4: [50=500 60=600 70=700] -> p0"), "p5 merged into p4");
    t.remove(70);
    t.remove(60);
    assert_eq!(t.dump(), "  inner p3: keys [30] children [p1 p2]\n\n  leaf  p1: [10=100 20=200] -> p2\n  leaf  p2: [30=300 40=400 50=500] -> p0\n\n");
    t.check().unwrap();
}
