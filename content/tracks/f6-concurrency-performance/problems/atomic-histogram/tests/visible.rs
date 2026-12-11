use solution::*;

use std::sync::Mutex;

/// What the starter does: one mutex around the counts.
#[allow(dead_code)]
struct Locked(Mutex<Vec<u64>>);

#[allow(dead_code)]
fn next(s: &mut u64) -> u64 {
    *s ^= *s << 13;
    *s ^= *s >> 7;
    *s ^= *s << 17;
    *s
}

/// The answer computed the slow way: sort the values and take the bucket top of the one at rank ceil(q * n).
#[allow(dead_code)]
fn reference(values: &[u64], q: f64) -> u64 {
    if values.is_empty() {
        return 0;
    }
    let mut v = values.to_vec();
    v.sort();
    let rank = ((q.clamp(0.0, 1.0) * v.len() as f64).ceil() as usize).max(1);
    upper_bound(bucket_of(v[rank - 1]))
}

#[test]
fn empty_histogram() {
    let h = Histogram::new();
    check!(
        r#"no values"#,
        (h.count(), h.quantile(0.5), h.quantile(1.0)),
        (0, 0, 0)
    );
}

#[test]
fn small_values_are_exact() {
    let h = Histogram::new();
    for v in [1, 2, 3, 100] {
        h.record(v);
    }
    check!(
        r#"record 1, 2, 3, 100: quantile(0.5)"#,
        (h.quantile(0.5), h.quantile(0.25), h.quantile(0.75)),
        (2, 1, 3)
    );
}

#[test]
fn a_big_value_reads_as_its_bucket_top() {
    let h = Histogram::new();
    h.record(1000);
    check!(
        r#"record 1000"#,
        (h.quantile(1.0), h.quantile(0.0)),
        (1007, 1007)
    );
}

#[test]
fn count_counts() {
    let h = Histogram::new();
    for v in [5, 5, 5, 9, 1_000_000] {
        h.record(v);
    }
    check!(r#"5 records"#, h.count(), 5);
}

#[test]
fn extremes_do_not_panic() {
    let h = Histogram::new();
    h.record(0);
    h.record(u64::MAX);
    check!(
        r#"0 and u64::MAX"#,
        (h.count(), h.quantile(0.0), h.quantile(1.0)),
        (2, 0, u64::MAX)
    );
}

#[test]
fn four_threads_beat_a_mutex_by_three() {
    let cores = std::thread::available_parallelism().map_or(1, |n| n.get());
    if cores < 4 {
        println!("skipped: fewer than four cores");
        return;
    }
    let locked = Locked(Mutex::new(vec![0; BUCKETS]));
    let yours = Histogram::new();
    let work = |record: &(dyn Fn(u64) + Sync)| {
        std::thread::scope(|s| {
            for t in 0..4u64 {
                s.spawn(move || {
                    let mut x = 0x9E37_79B9_7F4A_7C15u64 ^ t;
                    for _ in 0..500_000 {
                        record(next(&mut x) % 200_000);
                    }
                });
            }
        });
    };
    anneal_prelude::assert_faster(
        "4 threads x 500k records",
        3.0,
        5,
        || work(&|v| locked.0.lock().unwrap()[bucket_of(v)] += 1),
        || work(&|v| yours.record(v)),
    );
    check!("every record was counted", yours.count() % 2_000_000, 0);
}
