//! Sections 3 and 4: next_up and next_down against std, why 0.1 + 0.2 is not 0.3, and catastrophic cancellation.

// `0.1f32 + 0.2f32 == 0.3f32` and `(1e16 + 1.0) - 1e16` look like no-ops to clippy; they are the lesson.
#![allow(clippy::eq_op)]

use crate::checks::Rng;
use crate::ulp::{approx_eq, next_down, next_up, ulp, ulps_between};

pub fn check_ulps(rng: &mut Rng) -> Vec<String> {
    let mut out = Vec::new();
    for _ in 0..5000 {
        let x = f64::from_bits(rng.next());
        if !x.is_finite() {
            continue;
        }
        assert_eq!(next_up(x).to_bits(), x.next_up().to_bits());
        assert_eq!(next_down(x).to_bits(), x.next_down().to_bits());
        if x != f64::MAX && x.abs() > f64::MIN_POSITIVE {
            assert_eq!(ulps_between(x, next_up(x)), 1);
            assert!(next_up(x) - x == ulp(x) || x < 0.0 && x - next_down(x) >= ulp(x) / 2.0);
        }
    }
    assert_eq!(ulps_between(-0.0, 0.0), 0);
    assert_eq!(ulps_between(-f64::from_bits(1), f64::from_bits(1)), 2); // across zero: two steps
    assert_eq!(ulp(1.0), f64::EPSILON);
    assert_eq!(ulp(2.0), 2.0 * f64::EPSILON);
    let s = 0.1 + 0.2;
    out.push(format!(
        "0.1 + 0.2 = {s:?} = {:.20}; 0.3 = {:.20}; ulps apart: {}",
        s,
        0.3,
        ulps_between(s, 0.3)
    ));
    out.push(format!(
        "  exact value of the double nearest 0.1: {:.60}",
        0.1f64
    ));
    assert!(s != 0.3 && ulps_between(s, 0.3) == 1 && approx_eq(s, 0.3, 1e-12, 1e-15));
    let (inf, nan) = (f64::INFINITY, f64::NAN);
    assert!(approx_eq(inf, inf, 1e-12, 1e-15));
    for (a, b) in [
        (1.0, inf),
        (-inf, 1.0),
        (inf, -inf),
        (f64::MAX, inf),
        (nan, nan),
    ] {
        assert!(!approx_eq(a, b, 1e-12, 1e-15), "{a} is not about {b}");
    }
    // the same sum in f32 happens to round differently: do not generalise from one example
    out.push(format!(
        "  in f32: 0.1+0.2 == 0.3 is {}",
        0.1f32 + 0.2f32 == 0.3f32
    ));
    // ten additions of 0.1 do not make 1.0, but ten cents as integers do
    let mut acc = 0.0;
    let mut cents = 0i64;
    for _ in 0..10 {
        acc += 0.1;
        cents += 10;
    }
    assert!(acc != 1.0 && cents == 100);
    out.push(format!(
        "  0.1 added ten times = {acc:?} ({} ulps from 1.0); ten times 10 cents = {cents}",
        ulps_between(acc, 1.0)
    ));
    out.push("ulp/nextafter: bit-twiddled next_up/next_down == std on 5000 random doubles; ulp(1) = 2^-52".to_string());
    out
}

// ============================================================ 4. cancellation
pub fn cancellation() -> Vec<String> {
    let mut out = Vec::new();
    let x = 1e-8f64;
    let naive = (1.0 - x.cos()) / (x * x);
    let stable = 2.0 * (x / 2.0).sin().powi(2) / (x * x);
    out.push(format!(
        "(1-cos x)/x^2 at x=1e-8 (true 0.5): naive {naive}, stable {stable}"
    ));
    assert!((naive - 0.5).abs() > 0.1 && (stable - 0.5).abs() < 1e-12);
    // x^2 - 1e8 x + 1 = 0: roots near 1e8 and 1e-8
    let (a, b, c) = (1.0f64, -1e8, 1.0);
    let d = (b * b - 4.0 * a * c).sqrt();
    let naive_small = (-b - d) / (2.0 * a);
    let q = -0.5 * (b + b.signum() * d);
    let stable_small = c / q;
    let truth = 1e-8 * (1.0 + 1e-16);
    let (en, es) = (
        (naive_small - truth).abs() / truth,
        (stable_small - truth).abs() / truth,
    );
    out.push(format!(
        "small root of x^2-1e8x+1: naive {naive_small:e} (rel err {en:.1e}), stable {stable_small:e} (rel err {es:.1e})"
    ));
    assert!(en > 1e-9 && es < 1e-14);
    // (a+b)-a loses b entirely when b is below half an ulp of a
    assert_eq!((1e16 + 1.0) - 1e16, 0.0);
    out
}
