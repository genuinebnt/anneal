use dbperf_conc::index::*;
use dbperf_conc::litmus::{self, Protocol};
use dbperf_conc::locktable::LockTable;
use dbperf_conc::timestamps::*;
use dbperf_conc::versions::*;
use perf_measure::rng::Rng;
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering::*};

fn all_indexes() -> Vec<(&'static str, Box<dyn Index>)> {
    vec![("mutex", Box::new(GlobalMutex::new())), ("rwlock", Box::new(LeafRw::new())), ("optimistic", Box::new(Optimistic::new()))]
}

#[test]
fn single_thread_every_index_equals_a_btreemap() {
    for (name, ix) in all_indexes() {
        let mut oracle: BTreeMap<u64, u64> = BTreeMap::new();
        let mut r = Rng(5);
        for i in 0..40_000u64 {
            let k = r.below(300_000);
            match r.below(3) {
                0 => {
                    let ok = ix.upsert(k, i);
                    // the leaf may be full: then the oracle must not take it either
                    let leaf_full = !ok;
                    if !leaf_full {
                        oracle.insert(k, i);
                    }
                }
                1 => {
                    let ok = ix.update(k, i);
                    assert_eq!(ok, oracle.contains_key(&k), "{name} update {k}");
                    if ok {
                        oracle.insert(k, i);
                    }
                }
                _ => assert_eq!(ix.get(k), oracle.get(&k).copied(), "{name} get {k}"),
            }
        }
        for (&k, &v) in &oracle {
            assert_eq!(ix.get(k), Some(v), "{name} final {k}");
        }
    }
}

#[test]
fn concurrent_readers_never_see_a_torn_or_foreign_value() {
    // value = key << 32 | sequence: a reader that sees another key's high half or a half-written word fails
    for (name, ix) in all_indexes() {
        let keys: Vec<u64> = (0..2000u64).map(|i| i * 17).collect();
        for &k in &keys {
            assert!(ix.upsert(k, k << 32));
        }
        let stop = std::sync::atomic::AtomicBool::new(false);
        std::thread::scope(|s| {
            for w in 0..2u64 {
                let (ix, keys, stop) = (&ix, &keys, &stop);
                s.spawn(move || {
                    let mut r = Rng(w + 1);
                    for seq in 1..60_000u64 {
                        let k = keys[r.below(keys.len() as u64) as usize];
                        assert!(ix.update(k, (k << 32) | (seq & 0xFFFF_FFFF)));
                    }
                    stop.store(true, Release);
                });
            }
            for t in 0..2u64 {
                let (ix, keys, stop) = (&ix, &keys, &stop);
                s.spawn(move || {
                    let mut r = Rng(100 + t);
                    while !stop.load(Acquire) {
                        let k = keys[r.below(keys.len() as u64) as usize];
                        let v = ix.get(k).unwrap_or_else(|| panic!("{name}: key {k} vanished"));
                        assert_eq!(v >> 32, k, "{name}: a value from another key or a torn word");
                    }
                });
            }
        });
    }
}

#[test]
fn writers_on_one_leaf_lose_no_update() {
    for (name, ix) in all_indexes() {
        // 4 threads each own 8 keys of the same leaf and write their own increasing counter
        for k in 0..32u64 {
            assert!(ix.upsert(k, 0));
        }
        std::thread::scope(|s| {
            for t in 0..4u64 {
                let ix = &ix;
                s.spawn(move || {
                    for n in 1..=5000u64 {
                        for j in 0..8 {
                            assert!(ix.update(t * 8 + j, n));
                        }
                    }
                });
            }
        });
        for k in 0..32 {
            assert_eq!(ix.get(k), Some(5000), "{name} key {k}");
        }
    }
}

fn collect<A: Allocator>(a: &A, threads: usize, per: usize) -> Vec<Vec<u64>> {
    std::thread::scope(|s| {
        let hs: Vec<_> = (0..threads)
            .map(|t| {
                s.spawn(move || {
                    let mut h = a.handle(t);
                    (0..per).map(|_| a.next(&mut h)).collect::<Vec<u64>>()
                })
            })
            .collect();
        hs.into_iter().map(|h| h.join().unwrap()).collect()
    })
}

fn unique_and_increasing(per_thread: Vec<Vec<u64>>, name: &str) {
    let mut all = Vec::new();
    for v in &per_thread {
        assert!(v.windows(2).all(|w| w[0] < w[1]), "{name}: a thread's stamps must increase");
        all.extend_from_slice(v);
    }
    let n = all.len();
    all.sort_unstable();
    all.dedup();
    assert_eq!(all.len(), n, "{name}: duplicate timestamp");
}

#[test]
fn every_allocator_is_unique_and_increasing_per_thread() {
    unique_and_increasing(collect(&Global::new(), 8, 20_000), "global");
    unique_and_increasing(collect(&Leased::<64>::new(), 8, 20_000), "leased");
    unique_and_increasing(collect(&Sharded::<4>::new(), 8, 20_000), "sharded");
    unique_and_increasing(collect(&Clock::new(), 8, 20_000), "clock");
}

#[test]
fn only_the_global_counter_respects_real_time_order_across_threads() {
    // leased blocks: thread A asks first and gets 0; thread B asks second and gets a block starting at 64; A then gets 1.
    // B's stamp (64) was issued before A's second (1) in real time, yet it is larger: not a commit order.
    let a = Leased::<64>::new();
    let (mut ha, mut hb) = (a.handle(0), a.handle(1));
    let first = a.next(&mut ha);
    let b = a.next(&mut hb);
    let second = a.next(&mut ha);
    assert!(first < b && second < b, "{first} {b} {second}");
    // the global counter has no such inversion: stamps follow call order
    let g = Global::new();
    let mut h = ();
    let v: Vec<u64> = (0..10).map(|_| g.next(&mut h)).collect();
    assert!(v.windows(2).all(|w| w[0] < w[1]));
}

#[test]
fn both_chains_return_the_newest_visible_version() {
    let mut r = Rng(9);
    for len in [0usize, 1, 2, 7, 50, 300] {
        let (mut l, mut v) = (ListChain::default(), VecChain::default());
        let mut ts = 0;
        let mut hist = vec![];
        for i in 0..len {
            ts += 1 + r.below(5);
            l.push(ts, i as u64);
            v.push(ts, i as u64);
            hist.push((ts, i as u64));
        }
        for snap in 0..ts + 10 {
            let want = hist.iter().rev().find(|e| e.0 <= snap).map(|e| e.1);
            assert_eq!(l.visible(snap), want, "list len {len} snap {snap}");
            assert_eq!(v.visible(snap), want, "vec len {len} snap {snap}");
        }
    }
}

#[test]
fn the_lock_table_gives_mutual_exclusion_and_reader_sharing() {
    for shards in [1usize, 4, 64] {
        let lt = LockTable::new(shards);
        let inside: Vec<AtomicU32> = (0..8).map(|_| AtomicU32::new(0)).collect();
        let readers_seen = AtomicU64::new(0);
        std::thread::scope(|s| {
            for t in 0..8u64 {
                let (lt, inside, readers_seen) = (&lt, &inside, &readers_seen);
                s.spawn(move || {
                    let mut r = Rng(t + 1);
                    for _ in 0..4000 {
                        let k = r.below(8);
                        if r.below(4) == 0 {
                            while !lt.try_exclusive(k) {
                                std::thread::yield_now();
                            }
                            assert_eq!(inside[k as usize].fetch_add(1000, AcqRel), 0, "writer entered a busy key {k}");
                            std::hint::spin_loop();
                            assert_eq!(inside[k as usize].fetch_sub(1000, AcqRel), 1000, "someone else entered with the writer");
                            lt.release_exclusive(k);
                        } else {
                            while !lt.try_shared(k) {
                                std::thread::yield_now();
                            }
                            let before = inside[k as usize].fetch_add(1, AcqRel);
                            assert!(before < 1000, "reader entered with a writer inside");
                            if before > 0 {
                                readers_seen.fetch_add(1, Relaxed);
                            }
                            inside[k as usize].fetch_sub(1, AcqRel);
                            lt.release_shared(k);
                        }
                    }
                });
            }
        });
        assert_eq!(lt.entries(), 0, "every lock released leaves no entry");
    }
}

#[test]
fn inserts_that_shift_a_leaf_never_show_a_reader_another_keys_value() {
    // The test above only overwrites values in place. Inserting into the middle of a leaf moves keys and values one slot
    // over, and a reader that skips its version check can pair a key with its neighbour's value.
    let ix = Optimistic::new();
    let leaves = 8u64;
    for l in 0..leaves {
        for j in 0..8 {
            let k = l * SPAN + j * 2;
            assert!(ix.upsert(k, k << 32));
        }
    }
    let done = std::sync::atomic::AtomicU32::new(0);
    std::thread::scope(|s| {
        for w in 0..2u64 {
            let (ix, done) = (&ix, &done);
            s.spawn(move || {
                let mut r = Rng(w + 3);
                for _ in 0..30_000 {
                    let l = r.below(leaves);
                    for _ in 0..12 {
                        let k = l * SPAN + r.below(7) * 2 + 1; // odd keys land between the even ones, shifting them
                        let _ = ix.upsert(k, k << 32);
                    }
                    ix.retain(l * SPAN, |k| k % 2 == 0); // back to the even keys, so the next round shifts again
                }
                done.fetch_add(1, Release);
            });
        }
        for t in 0..2u64 {
            let (ix, done) = (&ix, &done);
            s.spawn(move || {
                let mut r = Rng(t + 500);
                while done.load(Acquire) < 2 {
                    let k = r.below(leaves) * SPAN + r.below(8) * 2;
                    let v = ix.get(k).unwrap_or_else(|| panic!("key {k} vanished"));
                    assert_eq!(v >> 32, k, "key {k} paired with a value of another key");
                }
            });
        }
    });
}

/// The correct protocol only: the broken ones are allowed to pass, because whether they fail depends on the machine.
#[test]
fn the_fenced_optimistic_read_never_accepts_a_torn_record() {
    for records in [1usize, 64] {
        let c = litmus::run(Protocol::Correct, records, 3, std::time::Duration::from_millis(300));
        assert!(c.accepted > 0 && c.writes > 0, "{c:?}");
        assert_eq!(c.torn, 0, "{c:?}");
    }
}
