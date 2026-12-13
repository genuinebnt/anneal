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
fn insert_returns_the_old_value() {
    let m = ShardedMap::new(4);
    let a = m.insert(1u32, 10u32);
    let b = m.insert(1, 11);
    check!(
        r#"insert(1, 10) then insert(1, 11)"#,
        (a, b),
        (None, Some(10))
    );
}

#[test]
fn get_and_remove() {
    let m = ShardedMap::new(4);
    m.insert(1u32, "a");
    m.insert(2, "b");
    let g = m.get(&1);
    let r = m.remove(&1);
    let after = m.get(&1);
    check!(
        r#"insert 1 and 2, get 1, remove 1, get 1"#,
        (g, r, after, m.len()),
        (Some("a"), Some("a"), None, 1)
    );
}

#[test]
fn missing_keys() {
    let m: ShardedMap<u32, u32> = ShardedMap::new(4);
    check!(
        r#"get and remove on an empty map"#,
        (m.get(&5), m.remove(&5), m.len(), m.is_empty()),
        (None, None, 0, true)
    );
}

#[test]
fn zero_shards_still_works() {
    let m = ShardedMap::new(0);
    m.insert(3u32, 9u32);
    check!(r#"ShardedMap::new(0), insert 3"#, m.get(&3), Some(9));
}

#[test]
fn a_thousand_keys_over_eight_shards() {
    let m = ShardedMap::new(8);
    for k in 0..1000u32 {
        m.insert(k, k * 2);
    }
    check!(
        r#"insert 1000 keys, read them all back"#,
        (m.len(), (0..1000u32).all(|k| m.get(&k) == Some(k * 2))),
        (1000, true)
    );
}

#[test]
fn four_threads_of_mostly_reads_beat_one_mutex() {
    if cores() < 2 {
        println!("skipped: one core, so there is nothing to contend for");
        return;
    }
    let single = Single(Mutex::new((0..10_000u64).map(|k| (k, k)).collect()));
    let yours = ShardedMap::new(16);
    for k in 0..10_000u64 {
        yours.insert(k, k);
    }
    let ops = 200_000;
    anneal_prelude::assert_faster(
        "4 threads x 200k operations, 90% reads",
        2.0,
        5,
        || {
            hammer(4, || {
                let mut s = 0x9E37_79B9_7F4A_7C15u64;
                for _ in 0..ops {
                    let (r, k) = (next(&mut s), next(&mut s) % 10_000);
                    if r % 10 == 0 {
                        single.0.lock().unwrap().insert(k, r);
                    } else {
                        std::hint::black_box(single.0.lock().unwrap().get(&k).copied());
                    }
                }
            })
        },
        || {
            hammer(4, || {
                let mut s = 0x9E37_79B9_7F4A_7C15u64;
                for _ in 0..ops {
                    let (r, k) = (next(&mut s), next(&mut s) % 10_000);
                    if r % 10 == 0 {
                        yours.insert(k, r);
                    } else {
                        std::hint::black_box(yours.get(&k));
                    }
                }
            })
        },
    );
}
