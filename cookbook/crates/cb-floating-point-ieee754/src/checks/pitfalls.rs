//! Sections 7 and 8: comparison pitfalls (NaN, signed zero, total order, hash keys, casts) and shortest round-trip
//! printing.

use std::cmp::Ordering;
use std::collections::HashMap;

use crate::checks::Rng;

// This check writes the surprising expressions on purpose (NaN != NaN, a known NaN cast, 0.0 == -0.0), so clippy's
// lints against them are off for it.
#[allow(
    clippy::eq_op,
    clippy::neg_cmp_op_on_partial_ord,
    clippy::cast_nan_to_int,
    clippy::assertions_on_constants
)]
pub fn comparison_pitfalls() -> Vec<String> {
    let mut out = Vec::new();
    let nan = f64::NAN;
    assert!(nan != nan && !(nan < 1.0) && !(nan > 1.0) && !(nan == nan));
    assert_eq!(nan.partial_cmp(&1.0), None);
    assert_eq!(0.0f64, -0.0);
    assert!(0.0f64.to_bits() != (-0.0f64).to_bits());
    assert!(
        (1.0 / 0.0f64).is_infinite() && 1.0 / 0.0f64 > 0.0 && 1.0 / -0.0f64 < 0.0,
        "signed zero is visible through division"
    );
    assert_eq!(0.0f64.total_cmp(&-0.0), Ordering::Greater);
    // sorting needs a total order: total_cmp places -NaN < -inf < ... < -0 < +0 < ... < inf < +NaN
    let mut v = [
        2.0,
        f64::NAN,
        -0.0,
        0.0,
        f64::NEG_INFINITY,
        -1.5,
        f64::INFINITY,
    ];
    v.sort_by(|a, b| a.total_cmp(b));
    let s: Vec<String> = v.iter().map(|x| format!("{x:?}")).collect();
    out.push(format!("sorted with total_cmp: {}", s.join(" ")));
    assert!(
        v[0] == f64::NEG_INFINITY
            && v[2].to_bits() == (-0.0f64).to_bits()
            && v[3].to_bits() == 0.0f64.to_bits()
            && v[6].is_nan()
    );
    // min/max ignore NaN (return the other operand); `<` based hand-written max does not
    assert_eq!(f64::NAN.max(1.0), 1.0);
    let hand_max = |a: f64, b: f64| if a > b { a } else { b };
    assert!(
        hand_max(1.0, f64::NAN).is_nan() && hand_max(f64::NAN, 1.0) == 1.0,
        "hand-written max is order dependent with NaN"
    );
    // floats are not Hash/Eq in Rust: use to_bits (and normalise -0.0 and NaN first) when you need a key
    let canon = |x: f64| {
        if x == 0.0 {
            0.0f64.to_bits()
        } else if x.is_nan() {
            f64::NAN.to_bits()
        } else {
            x.to_bits()
        }
    };
    let mut m: HashMap<u64, i32> = HashMap::new();
    *m.entry(canon(0.0)).or_default() += 1;
    *m.entry(canon(-0.0)).or_default() += 1;
    *m.entry(canon(f64::NAN)).or_default() += 1;
    *m.entry(canon(-f64::NAN)).or_default() += 1;
    assert_eq!(m.len(), 2);
    // `as` casts saturate and send NaN to 0
    assert_eq!(f64::NAN as i32, 0);
    assert_eq!(1e20f64 as i32, i32::MAX);
    assert_eq!(-1e20f64 as i32, i32::MIN);
    // (x == y) does not imply 1/x == 1/y
    assert!(0.0 == -0.0 && 1.0 / 0.0 != 1.0 / -0.0);
    out.push("comparison pitfalls ok: NaN, signed zero, total_cmp order, min/max, hash keys, saturating casts".to_string());
    out
}

// ============================================================ 8. round-trip formatting
fn digits_of(x: f64) -> usize {
    // number of significant digits in the shortest `{:e}` form, e.g. "1.2345e-3" -> 5
    let s = format!("{x:e}");
    s.split('e')
        .next()
        .unwrap()
        .chars()
        .filter(|c| c.is_ascii_digit())
        .count()
}

pub fn roundtrip(rng: &mut Rng) -> Vec<String> {
    let mut out = Vec::new();
    let (mut checked, mut max_digits) = (0, 0);
    for _ in 0..20_000 {
        let x = f64::from_bits(rng.next());
        if !x.is_finite() {
            continue;
        }
        let s = format!("{x:?}");
        let y: f64 = s.parse().unwrap();
        assert_eq!(x.to_bits(), y.to_bits(), "parse(print(x)) == x for {s}");
        // shortest: with one digit fewer (correctly rounded) the value no longer round-trips
        let d = digits_of(x);
        max_digits = max_digits.max(d);
        if d > 1 {
            let shorter = format!("{:.*e}", d - 2, x);
            assert!(
                shorter.parse::<f64>().unwrap().to_bits() != x.to_bits(),
                "{s} is not shortest: {shorter}"
            );
        }
        let f = f32::from_bits(rng.next() as u32);
        if f.is_finite() {
            assert_eq!(
                format!("{f:?}").parse::<f32>().unwrap().to_bits(),
                f.to_bits()
            );
        }
        checked += 1;
    }
    out.push(format!(
        "round trip: {checked} random doubles print to the shortest string that parses back bit-exactly (max {max_digits} digits; 17 always suffice)"
    ));
    assert!(max_digits <= 17);
    assert_eq!(format!("{}", 0.1 + 0.2), "0.30000000000000004");
    assert_eq!(format!("{}", 0.1f32 + 0.2f32), "0.3"); // f32 prints shorter: fewer bits to identify
    assert_eq!(format!("{:?}", 1e21), "1e21");
    assert_eq!(format!("{:?}", 5e-324), "5e-324");
    out
}
