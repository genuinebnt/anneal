//! The storage formats: every f16 bit pattern, nearest rounding, bf16 error, and the f16, bf16 and i8 dot products.

use crate::Rng;
use crate::checks::support::{EPS, assert_close, dot_f64};
use crate::storage::{
    bf16_to_f32, dot_bf16, dot_f16, dot_i8, f16_to_f32, f32_to_bf16, f32_to_f16, l2_i8, quantize_i8,
};

pub fn test_half_and_int8() {
    // f16: every bit pattern survives f16 -> f32 -> f16 (NaN only needs to stay NaN)
    for h in 0..=u16::MAX {
        let f = f16_to_f32(h);
        if f.is_nan() {
            assert!(f16_to_f32(f32_to_f16(f)).is_nan());
        } else {
            assert_eq!(f32_to_f16(f), h, "f16 roundtrip of {h:#06x}");
        }
    }
    // f32 -> f16 must be the NEAREST representable half (check the two neighbours).
    let mut rng = Rng(0xf16f16);
    let mut worst_rel = 0.0f64;
    for _ in 0..200_000 {
        let x = rng.gauss() * 10f32.powi(rng.below(7) as i32 - 3);
        let h = f32_to_f16(x);
        let y = f16_to_f32(h);
        for nb in [h.wrapping_add(1), h.wrapping_sub(1)] {
            let z = f16_to_f32(nb);
            if z.is_finite() && (nb ^ h) & 0x8000 == 0 {
                assert!(
                    (x - y).abs() <= (x - z).abs(),
                    "f16 rounding of {x} chose {y}, neighbour {z} is nearer"
                );
            }
        }
        if x.abs() > 6.2e-5 && x.abs() < 60000.0 {
            worst_rel = worst_rel.max(((x - y) / x).abs() as f64);
        }
    }
    assert!(
        worst_rel <= 2f64.powi(-11) * 1.0001,
        "f16 relative error {worst_rel:e} exceeds 2^-11"
    );
    assert_eq!(f16_to_f32(f32_to_f16(1e6)), f32::INFINITY);
    assert_eq!(f16_to_f32(f32_to_f16(65504.0)), 65504.0); // largest finite half
    // bf16: 8 exponent bits keep f32 range; 8 bits of precision give relative error <= 2^-8
    let mut worst_bf = 0.0f64;
    for _ in 0..200_000 {
        let x = rng.gauss() * 10f32.powi(rng.below(60) as i32 - 30);
        let y = bf16_to_f32(f32_to_bf16(x));
        worst_bf = worst_bf.max(((x - y) / x).abs() as f64);
    }
    assert!(
        worst_bf <= 2f64.powi(-8) * 1.0001,
        "bf16 relative error {worst_bf:e}"
    );
    println!(
        "f16: 65536 patterns round-trip, nearest-rounding verified, rel err {:.2e} (<= 2^-11); bf16 rel err {:.2e} (<= 2^-8)",
        worst_rel, worst_bf
    );

    // dot products on stored formats are checked against the f64 dot of the DECODED values (exact kernel check) ...
    let mut rng = Rng(0xdd);
    for _ in 0..500 {
        let dim = [1usize, 7, 8, 9, 33, 100, 129, 300, 768][rng.below(9)];
        let a: Vec<f32> = (0..dim).map(|_| rng.gauss()).collect();
        let b: Vec<f32> = (0..dim).map(|_| rng.gauss()).collect();
        let (ah, bh): (Vec<u16>, Vec<u16>) = (
            a.iter().map(|x| f32_to_f16(*x)).collect(),
            b.iter().map(|x| f32_to_f16(*x)).collect(),
        );
        let (da, db): (Vec<f32>, Vec<f32>) = (
            ah.iter().map(|h| f16_to_f32(*h)).collect(),
            bh.iter().map(|h| f16_to_f32(*h)).collect(),
        );
        let (want, abs) = dot_f64(&da, &db);
        assert_close(
            "dot_f16",
            dot_f16(&ah, &bh) as f64,
            want,
            (dim as f64 + 8.0) * EPS * abs + 1e-30,
        );
        let (ab, bb): (Vec<u16>, Vec<u16>) = (
            a.iter().map(|x| f32_to_bf16(*x)).collect(),
            b.iter().map(|x| f32_to_bf16(*x)).collect(),
        );
        let (da, db): (Vec<f32>, Vec<f32>) = (
            ab.iter().map(|h| bf16_to_f32(*h)).collect(),
            bb.iter().map(|h| bf16_to_f32(*h)).collect(),
        );
        let (want, abs) = dot_f64(&da, &db);
        assert_close(
            "dot_bf16",
            dot_bf16(&ab, &bb) as f64,
            want,
            (dim as f64 + 8.0) * EPS * abs + 1e-30,
        );
        // ... and the i8 integer dot is EXACT; the dequantised result obeys a rigorous quantisation bound.
        let (qa, qb) = (quantize_i8(&a), quantize_i8(&b));
        let exact: i64 =
            qa.q.iter()
                .zip(&qb.q)
                .map(|(x, y)| *x as i64 * *y as i64)
                .sum();
        assert_eq!(dot_i8(&qa.q, &qb.q) as i64, exact);
        let l2exact: i64 =
            qa.q.iter()
                .zip(&qb.q)
                .map(|(x, y)| (*x as i64 - *y as i64).pow(2))
                .sum();
        assert_eq!(l2_i8(&qa.q, &qb.q) as i64, l2exact);
        let approx = dot_i8(&qa.q, &qb.q) as f64 * qa.scale as f64 * qb.scale as f64;
        let (truth, _) = dot_f64(&a, &b);
        let (ea, eb) = (qa.scale as f64 / 2.0, qb.scale as f64 / 2.0);
        let (sa, sb): (f64, f64) = (
            a.iter().map(|x| x.abs() as f64).sum(),
            b.iter().map(|x| x.abs() as f64).sum(),
        );
        let bound = ea * sb + eb * sa + dim as f64 * ea * eb;
        assert!(
            (approx - truth).abs() <= bound * 1.001 + 1e-9,
            "i8 dot error {} > bound {bound}",
            (approx - truth).abs()
        );
    }
    println!(
        "dot_f16 / dot_bf16 match f64 oracle on decoded values; i8 dot and L2 are exact in i32; dequantised error within the proven bound"
    );
}
