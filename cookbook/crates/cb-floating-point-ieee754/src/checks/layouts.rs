//! Section 1: hand decoding against the hardware on random f64 and f32 patterns, the special encodings, and gradual
//! underflow.

use crate::checks::Rng;
use crate::layout::{Class, F16, F32, F64, MINI8, decode, encode, value};

pub fn check_layouts(rng: &mut Rng) -> Vec<String> {
    let mut out = Vec::new();
    for _ in 0..20_000 {
        let bits = rng.next();
        let x = f64::from_bits(bits);
        let p = decode(F64, bits);
        assert_eq!(encode(F64, &p), bits, "encode(decode(bits)) == bits");
        let v = value(F64, bits);
        assert!(
            v.to_bits() == bits || (v.is_nan() && x.is_nan()),
            "hand decode == hardware for {bits:#x}"
        );
        assert_eq!(
            p.class == Class::Subnormal,
            x.classify() == std::num::FpCategory::Subnormal
        );
        assert_eq!(p.class == Class::Nan, x.is_nan());
        let b32 = (bits >> 32) as u32;
        let y = f32::from_bits(b32);
        let v32 = value(F32, b32 as u64);
        assert!(
            v32 == y as f64 || (v32.is_nan() && y.is_nan()),
            "f32 decode {b32:#x}"
        );
    }
    // special encodings
    assert_eq!(value(F64, 0x7FF0_0000_0000_0000), f64::INFINITY);
    assert_eq!(value(F64, 1), 5e-324); // smallest subnormal
    assert_eq!(value(F64, 0x0010_0000_0000_0000), f64::MIN_POSITIVE);
    assert_eq!(value(F16, 0x7BFF), 65504.0); // largest finite binary16
    assert_eq!(value(MINI8, 0x77), 240.0); // largest finite 1-4-3 value
    // binary16 codes are monotone in their bit pattern for positive values
    for c in 1..F16.inf_code() {
        assert!(value(F16, c) > value(F16, c - 1));
    }
    out.push("layouts: hand decode/encode == hardware on 20000 random f64 and f32 patterns; f16 monotone; 1-4-3 max = 240".to_string());
    // gradual underflow: x - y == 0 only when x == y, because subnormals fill the gap around zero
    for _ in 0..2000 {
        let a = f64::from_bits(
            rng.next() & 0x000F_FFFF_FFFF_FFFF | (0x0010_0000_0000_0000 * (rng.next() % 3)),
        );
        let b = f64::from_bits(
            rng.next() & 0x000F_FFFF_FFFF_FFFF | (0x0010_0000_0000_0000 * (rng.next() % 3)),
        );
        assert_eq!(
            a - b == 0.0,
            a == b,
            "gradual underflow keeps x-y==0 <=> x==y"
        );
    }
    out
}
