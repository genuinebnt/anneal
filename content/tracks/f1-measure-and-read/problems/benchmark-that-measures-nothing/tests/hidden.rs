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
fn one_iteration() {
    let ns = ns_per_call(1, || spin(3, 2000));
    check!(r#"iters = 1 of a spin(2000)"#, ns > 0.0, true);
}

#[test]
fn state_persists_between_calls() {
    let mut v = Vec::new();
    ns_per_call(40, || v.push(v.len() as u32));
    check!(
        r#"f appends to a Vec on each call"#,
        v,
        (0..40).collect::<Vec<u32>>()
    );
}

#[test]
fn any_return_type() {
    let mut n = 0;
    let ns = ns_per_call(100, || {
        n += 1;
        format!("call {n}")
    });
    check!(r#"f returns a String"#, (ns >= 0.0, n), (true, 100));
}

#[test]
fn unit_return_type() {
    let ns = ns_per_call(10, || ());
    check!(r#"f returns ()"#, ns >= 0.0, true);
}

#[test]
fn a_trivial_closure_is_finite() {
    let mut x = 1u64;
    let ns = ns_per_call(1_000_000, || {
        x = x.wrapping_mul(6364136223846793005).wrapping_add(1);
        x
    });
    check!(
        r#"a million calls of a cheap closure"#,
        ns.is_finite() && ns >= 0.0,
        true
    );
}

#[test]
fn doubling_iters_keeps_the_average() {
    let a = measured_ns(1000, 1000);
    let b = measured_ns(2000, 1000);
    check!(
        r#"spin(1000) at 1000 and at 2000 iterations"#,
        (0.5..=2.0).contains(&(b / a)),
        true
    );
}

#[test]
fn ten_times_the_work_reads_about_ten_times() {
    let small = measured_ns(2000, 500);
    let big = measured_ns(2000, 5000);
    check!(
        r#"spin(500) against spin(5000)"#,
        (5.0..=20.0).contains(&(big / small)),
        true
    );
}

#[test]
fn a_slow_closure_is_not_rounded_to_zero() {
    let ns = ns_per_call(10, || std::thread::sleep(Duration::from_millis(1)));
    check!(
        r#"10 calls that sleep 1 ms"#,
        (900_000.0..30_000_000.0).contains(&ns),
        true
    );
}

#[test]
fn random_work_sizes_track_the_reference() {
    let mut rng = anneal_prelude::Rng::new(7101);
    for _ in 0..6 {
        let rounds = rng.int(300, 3000) as u32;
        let iters = rng.int(500, 3000) as u32;
        let (got, want) = (measured_ns(iters, rounds), reference_ns(iters, rounds));
        let ratio = got / want;
        check!(
            format!("spin({rounds}) x {iters}: measured {got:.0} ns, reference {want:.0} ns"),
            (0.5..=2.0).contains(&ratio),
            true
        );
    }
}
