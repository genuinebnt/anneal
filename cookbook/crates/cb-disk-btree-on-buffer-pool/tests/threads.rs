//! Latch crabbing under real threads.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use disk_btree_on_buffer_pool::rng::Rng;
use disk_btree_on_buffer_pool::{BTree, MemStorage, Params};

const THREADS: u64 = 8;

#[test]
fn threads_with_interleaved_keys_share_leaves_and_still_agree_with_oracles() {
    // Thread t owns keys k where k % 8 == t, so neighbouring keys belong to different threads and every leaf is contended.
    let t = BTree::open(Arc::new(MemStorage::new()), 160, Params::new(4, 4));
    let models: Vec<BTreeMap<u64, u64>> = std::thread::scope(|s| {
        let handles: Vec<_> = (0..THREADS)
            .map(|id| {
                let t = &t;
                s.spawn(move || {
                    let mut rng = Rng(100 + id);
                    let mut m = BTreeMap::new();
                    for step in 0..3000u64 {
                        let k = rng.below(400) * THREADS + id;
                        if rng.below(10) < if step < 1500 { 7 } else { 3 } {
                            assert_eq!(t.insert(k, step), m.insert(k, step));
                        } else {
                            assert_eq!(t.remove(k), m.remove(&k));
                        }
                        if step % 7 == 0 {
                            assert_eq!(t.get(k), m.get(&k).copied());
                        }
                    }
                    m
                })
            })
            .collect();
        handles.into_iter().map(|h| h.join().unwrap()).collect()
    });
    let mut want = BTreeMap::new();
    for m in models {
        want.extend(m);
    }
    assert_eq!(t.to_vec(), want.into_iter().collect::<Vec<_>>());
    let shape = t.check().unwrap();
    assert!(shape.height >= 4, "{shape:?}");
}

#[test]
fn overlapping_writers_with_concurrent_readers_and_scanners() {
    // Every value is 2 * key, so a reader can check whatever it sees even though the contents change underneath it.
    let t = BTree::open(Arc::new(MemStorage::new()), 160, Params::new(3, 4));
    let stop = AtomicBool::new(false);
    std::thread::scope(|s| {
        let writers: Vec<_> = (0..4u64)
            .map(|id| {
                let t = &t;
                s.spawn(move || {
                    let mut rng = Rng(7 + id);
                    for _ in 0..4000 {
                        let k = rng.below(300);
                        if rng.below(2) == 0 {
                            t.insert(k, 2 * k);
                        } else {
                            t.remove(k);
                        }
                    }
                })
            })
            .collect();
        for id in 0..3u64 {
            let (t, stop) = (&t, &stop);
            s.spawn(move || {
                let mut rng = Rng(900 + id);
                while !stop.load(Ordering::Relaxed) {
                    let k = rng.below(300);
                    if let Some(v) = t.get(k) {
                        assert_eq!(v, 2 * k);
                    }
                    let lo = rng.below(300);
                    let mut prev = None;
                    for (k, v) in t.range(lo, Some(lo + 50)) {
                        assert_eq!(v, 2 * k);
                        assert!(k >= lo && k < lo + 50 && prev.is_none_or(|p| p < k), "scan out of order");
                        prev = Some(k);
                    }
                }
            });
        }
        for w in writers {
            w.join().unwrap();
        }
        stop.store(true, Ordering::Relaxed);
    });
    let shape = t.check().unwrap();
    let all = t.to_vec();
    assert_eq!(all.len(), shape.entries);
    for (k, v) in all {
        assert_eq!(t.get(k), Some(v));
        assert_eq!(v, 2 * k);
    }
}
