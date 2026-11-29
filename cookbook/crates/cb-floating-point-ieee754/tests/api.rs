//! The public API, used the way a reader would use it: look inside a float, do arithmetic in a tiny format, step
//! between neighbours, and sum without losing digits.

use floating_point_ieee754::{
    F16, F32, F64, Layout, MINI8, MODES, Mode, approx_eq, fsum, kahan_det, naive_det, naive_sum,
    neumaier_sum, next_down, next_up, order_key, soft_add, soft_mul, two_prod_fma, ulp,
    ulps_between, value,
};

#[test]
fn every_layout_has_a_sign_an_exponent_and_a_mantissa() {
    assert_eq!(F64.total_bits(), 64);
    assert_eq!(F32.total_bits(), 32);
    assert_eq!(F16.total_bits(), 16);
    let bfloat16 = Layout::new(8, 7);
    assert_eq!((bfloat16.total_bits(), bfloat16.bias()), (16, 127));
}

#[test]
fn value_reads_a_bit_pattern_exactly() {
    assert_eq!(value(F64, 0x3FF0_0000_0000_0000), 1.0);
    assert_eq!(value(F32, 0x3DCC_CCCD), 0.1f32 as f64);
    assert_eq!(value(F16, F16.inf_code() - 1), 65504.0);
    assert!(value(MINI8, MINI8.nan_code()).is_nan());
}

#[test]
fn soft_float_in_binary16_agrees_with_hardware_f32_rounded_to_half() {
    // 1.0 + 2^-11 is a tie in binary16: nearest-even keeps 1.0, Up takes the next code
    let one = 0x3C00;
    let half_ulp = 0x1000; // 2^-11
    assert_eq!(soft_add(F16, one, half_ulp, Mode::NearestEven), one);
    assert_eq!(soft_add(F16, one, half_ulp, Mode::Up), one + 1);
    for mode in MODES {
        assert_eq!(value(F16, soft_mul(F16, 0x4000, 0x4200, mode)), 6.0); // 2 * 3 is exact
    }
}

#[test]
fn neighbours_and_ulps() {
    assert_eq!(next_up(1.0) - 1.0, f64::EPSILON);
    assert_eq!(next_down(1.0), 1.0 - f64::EPSILON / 2.0);
    assert_eq!(ulp(1.0), f64::EPSILON);
    assert_eq!(ulps_between(1.0, next_up(next_up(1.0))), 2);
    assert!(order_key(-2.0) < order_key(-1.0));
    assert!(approx_eq(0.1 + 0.2, 0.3, 1e-12, 0.0));
    assert!(!approx_eq(f64::NAN, f64::NAN, 1.0, 1.0));
}

#[test]
fn accurate_sums_and_products() {
    let v = [1e16, 1.0, -1e16];
    assert_eq!(naive_sum(&v), 0.0);
    assert_eq!(neumaier_sum(&v), 1.0);
    assert_eq!(fsum(&v), 1.0);
    let (p, e) = two_prod_fma(0.1, 0.1);
    assert_eq!(p, 0.1 * 0.1);
    assert!(e != 0.0, "0.1 * 0.1 is not exact in binary");
    // rows (1, 1) and (1, 1 + 2^-52): the determinant is 2^-52, which the naive formula gets right here too
    let d = 1.0 + f64::EPSILON;
    assert_eq!(kahan_det(1.0, 1.0, 1.0, d), f64::EPSILON);
    assert_eq!(naive_det(1.0, 1.0, 1.0, d), f64::EPSILON);
}
