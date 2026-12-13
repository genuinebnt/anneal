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
fn bucket_tops_are_consistent() {
    let ok = [
        0u64,
        1,
        63,
        64,
        65,
        127,
        128,
        1000,
        123_456_789,
        1 << 40,
        u64::MAX,
    ]
    .iter()
    .all(|&v| {
        let top = upper_bound(bucket_of(v));
        top >= v && (top - v) as f64 <= v as f64 / 32.0 + 1.0
    });
    check!(
        r#"upper_bound(bucket_of(v)) >= v and within 1/32"#,
        ok,
        true
    );
}

#[test]
fn eight_threads_lose_nothing() {
    let h = Histogram::new();
    std::thread::scope(|s| {
        for _ in 0..8 {
            s.spawn(|| {
                for _ in 0..100_000 {
                    h.record(1000);
                }
            });
        }
    });
    check!(
        r#"8 threads x 100,000 records of the same value"#,
        (h.count(), h.quantile(0.5)),
        (800_000, 1007)
    );
}

#[test]
fn eight_threads_in_different_buckets() {
    let h = Histogram::new();
    std::thread::scope(|s| {
        for t in 0..8u64 {
            let h = &h;
            s.spawn(move || {
                for _ in 0..50_000 {
                    h.record(t * 10);
                }
            });
        }
    });
    check!(
        r#"thread t records value t * 10, 50,000 times"#,
        (
            h.count(),
            (0..8)
                .map(|t| h.quantile((t + 1) as f64 / 8.0))
                .collect::<Vec<_>>()
        ),
        (400_000, vec![0, 10, 20, 30, 40, 50, 60, 71])
    );
}

#[test]
fn a_reader_during_writes_sees_a_growing_count() {
    let h = Histogram::new();
    let mut ok = true;
    std::thread::scope(|s| {
        for _ in 0..4 {
            s.spawn(|| (0..100_000).for_each(|i| h.record(i)));
        }
        let mut last = 0;
        for _ in 0..200 {
            let now = h.count();
            ok &= now >= last && now <= 400_000;
            last = now;
        }
    });
    check!(
        r#"polls count while 4 threads record"#,
        (ok, h.count()),
        (true, 400_000)
    );
}

#[test]
fn quantile_above_one_is_the_maximum() {
    let h = Histogram::new();
    for v in [10, 20, 30] {
        h.record(v);
    }
    check!(
        r#"q = 2.0 and q = -1.0"#,
        (h.quantile(2.0), h.quantile(-1.0)),
        (30, 10)
    );
}

#[test]
fn the_median_of_two_is_the_lower() {
    let h = Histogram::new();
    h.record(10);
    h.record(20);
    check!(r#"record 10 and 20: quantile(0.5)"#, h.quantile(0.5), 10);
}

#[test]
fn the_histogram_is_shareable() {
    fn both<T: Sync + Send>() -> bool {
        true
    }
    let ok = both::<Histogram>();
    check!(r#"Histogram is Sync and Send"#, ok, true);
}

#[test]
fn random_values_give_the_reference_quantiles() {
    let mut rng = anneal_prelude::Rng::new(8707);
    for _ in 0..200 {
        let n = rng.int(0, 200) as usize;
        let scale = *rng.pick(&[10u64, 100, 10_000, 1_000_000, 1 << 40]);
        let values: Vec<u64> = (0..n).map(|_| rng.int(0, scale as i64) as u64).collect();
        let h = Histogram::new();
        values.iter().for_each(|&v| h.record(v));
        for q in [0.0, 0.01, 0.5, 0.9, 0.99, 1.0] {
            check!(
                format!("{n} values up to {scale}, quantile {q}"),
                h.quantile(q),
                reference(&values, q)
            );
        }
    }
}
