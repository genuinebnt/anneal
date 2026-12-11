use solution::*;

#[allow(dead_code)]
fn cores() -> usize {
    std::thread::available_parallelism().map_or(1, |n| n.get())
}

/// Runs `work` on `threads` threads at once and waits for all of them.
#[allow(dead_code)]
fn hammer(threads: usize, work: impl Fn() + Sync) {
    std::thread::scope(|s| {
        for _ in 0..threads {
            s.spawn(&work);
        }
    });
}

use std::collections::HashMap;
use std::sync::Mutex;

/// The starter's layout, kept here so the test can time against it.
#[allow(dead_code)]
struct Single(Mutex<HashMap<u64, u64>>);

#[allow(dead_code)]
fn next(s: &mut u64) -> u64 {
    *s ^= *s << 13;
    *s ^= *s >> 7;
    *s ^= *s << 17;
    *s
}

#[test]
fn one_shard() {
    let m = ShardedMap::new(1);
    for k in 0..100u32 {
        m.insert(k, k);
    }
    check!(
        r#"ShardedMap::new(1) holds 100 keys"#,
        (m.len(), m.get(&99)),
        (100, Some(99))
    );
}

#[test]
fn sixty_four_shards() {
    let m = ShardedMap::new(64);
    for k in 0..1000u32 {
        m.insert(k, k);
    }
    check!(
        r#"ShardedMap::new(64) holds 1000 keys"#,
        (m.len(), m.get(&999)),
        (1000, Some(999))
    );
}

#[test]
fn string_keys() {
    let m = ShardedMap::new(4);
    m.insert("a".to_string(), "x".to_string());
    m.insert("b".to_string(), "y".to_string());
    check!(
        r#"String keys and values"#,
        (m.get(&"b".to_string()), m.len()),
        (Some("y".to_string()), 2)
    );
}

#[test]
fn get_returns_a_copy() {
    let m = ShardedMap::new(4);
    m.insert(1u32, 10u32);
    let before = m.get(&1);
    m.insert(1, 20);
    check!(
        r#"change the map after get"#,
        (before, m.get(&1)),
        (Some(10), Some(20))
    );
}

#[test]
fn remove_then_insert_again() {
    let m = ShardedMap::new(4);
    m.insert(1u32, 1u32);
    check!(
        r#"remove, then insert the same key"#,
        (m.remove(&1), m.insert(1, 5), m.get(&1)),
        (Some(1), None, Some(5))
    );
}

#[test]
fn concurrent_disjoint_inserts() {
    let m = ShardedMap::new(16);
    std::thread::scope(|s| {
        for t in 0..8u64 {
            let m = &m;
            s.spawn(move || {
                for k in t * 5000..(t + 1) * 5000 {
                    m.insert(k, k);
                }
            });
        }
    });
    check!(
        r#"8 threads insert 5000 keys each"#,
        (m.len(), (0..40_000u64).all(|k| m.get(&k) == Some(k))),
        (40_000, true)
    );
}

#[test]
fn concurrent_insert_and_remove() {
    let m = ShardedMap::new(8);
    std::thread::scope(|s| {
        for t in 0..4u64 {
            let m = &m;
            s.spawn(move || {
                for k in t * 4000..(t + 1) * 4000 {
                    m.insert(k, k);
                }
                for k in (t * 4000..(t + 1) * 4000).filter(|k| k % 2 == 1) {
                    m.remove(&k);
                }
            });
        }
    });
    check!(
        r#"4 threads insert 4000 keys, remove the odd ones"#,
        (
            m.len(),
            (0..16_000u64).all(|k| m.get(&k).is_some() == (k % 2 == 0))
        ),
        (8000, true)
    );
}

#[test]
fn readers_see_a_value_or_nothing() {
    let m = ShardedMap::new(4);
    let mut ok = true;
    std::thread::scope(|s| {
        s.spawn(|| {
            for k in 0..5000u64 {
                m.insert(k, k + 1);
            }
        });
        for k in 0..5000u64 {
            let v = m.get(&k);
            ok &= v.is_none() || v == Some(k + 1);
        }
    });
    check!(r#"readers poll while a writer inserts"#, ok, true);
}

#[test]
fn the_map_can_be_shared() {
    fn assert_sync<T: Sync + Send>() {}
    assert_sync::<ShardedMap<u64, String>>();
}

#[test]
fn two_readers_of_one_shard_run_at_the_same_time() {
    use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
    use std::sync::Arc;
    use std::time::{Duration, Instant};
    // A value whose clone waits (up to 300 ms) for another clone to be running, and records the most it saw at once.
    struct Meet {
        active: Arc<AtomicUsize>,
        most: Arc<AtomicUsize>,
    }
    impl Clone for Meet {
        fn clone(&self) -> Meet {
            let now = self.active.fetch_add(1, SeqCst) + 1;
            self.most.fetch_max(now, SeqCst);
            let start = Instant::now();
            while self.active.load(SeqCst) < 2 && start.elapsed() < Duration::from_millis(300) {
                std::hint::spin_loop();
            }
            self.most.fetch_max(self.active.load(SeqCst), SeqCst);
            self.active.fetch_sub(1, SeqCst);
            Meet {
                active: self.active.clone(),
                most: self.most.clone(),
            }
        }
    }
    let (active, most) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)));
    let m = ShardedMap::new(1);
    m.insert(
        1u32,
        Meet {
            active: active.clone(),
            most: most.clone(),
        },
    );
    std::thread::scope(|s| {
        for _ in 0..2 {
            s.spawn(|| m.get(&1).is_some());
        }
    });
    check!(
        "two get calls on one shard, each clone waits for the other",
        most.load(SeqCst),
        2
    );
}

#[test]
fn random_operations_match_a_hashmap() {
    let mut rng = anneal_prelude::Rng::new(8303);
    for _ in 0..200 {
        let shards = rng.int(0, 9) as usize;
        let m: ShardedMap<u32, u32> = ShardedMap::new(shards);
        let mut model: HashMap<u32, u32> = HashMap::new();
        let mut log = Vec::new();
        for _ in 0..rng.int(0, 40) {
            let (k, v) = (rng.int(0, 12) as u32, rng.int(0, 99) as u32);
            match rng.below(3) {
                0 => {
                    log.push(format!("insert({k}, {v})"));
                    check!(
                        format!("{shards} shards: {}", log.join(", ")),
                        m.insert(k, v),
                        model.insert(k, v)
                    );
                }
                1 => {
                    log.push(format!("remove({k})"));
                    check!(
                        format!("{shards} shards: {}", log.join(", ")),
                        m.remove(&k),
                        model.remove(&k)
                    );
                }
                _ => {
                    log.push(format!("get({k})"));
                    check!(
                        format!("{shards} shards: {}", log.join(", ")),
                        m.get(&k),
                        model.get(&k).copied()
                    );
                }
            }
            check!(
                format!("{shards} shards: len after {}", log.join(", ")),
                m.len(),
                model.len()
            );
        }
    }
}
