use solution::*;

use std::time::{Duration, Instant};

/// A loop that depends on its own previous result, so the compiler can neither hoist it nor fold it.
#[allow(dead_code)]
fn spin(mut s: u64, rounds: u32) -> u64 {
    for _ in 0..rounds {
        s ^= s << 13;
        s ^= s >> 7;
        s ^= s << 17;
    }
    s
}

/// What a correct measurement of `spin` should read: the same loop timed by hand, result kept alive with `black_box`.
/// Best of three, so one slow patch on the machine does not decide a test.
#[allow(dead_code)]
fn reference_ns(iters: u32, rounds: u32) -> f64 {
    (0..3)
        .map(|_| {
            let mut s = 1u64;
            let start = Instant::now();
            for _ in 0..iters {
                s = std::hint::black_box(spin(s, rounds));
            }
            start.elapsed().as_nanos() as f64 / iters as f64
        })
        .fold(f64::MAX, f64::min)
}

#[allow(dead_code)]
fn measured_ns(iters: u32, rounds: u32) -> f64 {
    (0..3)
        .map(|_| {
            let mut s = 1u64;
            ns_per_call(iters, || {
                s = spin(s, rounds);
                s
            })
        })
        .fold(f64::MAX, f64::min)
}

#[test]
fn calls_f_exactly_iters_times() {
    let mut n = 0u32;
    ns_per_call(250, || {
        n += 1;
    });
    check!(r#"iters = 250, f counts its calls"#, n, 250);
}

#[test]
fn zero_iterations() {
    let mut called = false;
    let ns = ns_per_call(0, || {
        called = true;
    });
    check!(
        r#"iters = 0: returns 0.0 and f is never called"#,
        (ns, called),
        (0.0, false)
    );
}

#[test]
fn returns_the_average_not_the_total() {
    let ns = ns_per_call(5, || std::thread::sleep(Duration::from_millis(2)));
    check!(
        r#"five calls that each sleep 2 ms"#,
        (1_800_000.0..30_000_000.0).contains(&ns),
        true
    );
}

#[test]
fn measures_pure_work() {
    check!(
        r#"spin(2000 rounds) x 2000, against a reference loop"#,
        (0.5..=2.0).contains(&(measured_ns(2000, 2000) / reference_ns(2000, 2000))),
        true
    );
}

#[test]
fn measures_short_work() {
    check!(
        r#"spin(200 rounds) x 20000, against a reference loop"#,
        (0.5..=2.0).contains(&(measured_ns(20_000, 200) / reference_ns(20_000, 200))),
        true
    );
}
