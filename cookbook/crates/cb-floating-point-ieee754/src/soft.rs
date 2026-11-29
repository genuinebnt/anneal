//! Section 2: soft float. Addition and multiplication from integer arithmetic only, for any small layout, in all five
//! rounding modes. `round_pack` is the heart of every FPU: keep m+1 bits, look at what was shifted out, decide.

use std::cmp::Ordering;

use crate::layout::{Class, Layout, Parts, decode};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Mode {
    NearestEven,
    NearestAway,
    TowardZero,
    Up,
    Down,
}

pub const MODES: [Mode; 5] = [
    Mode::NearestEven,
    Mode::NearestAway,
    Mode::TowardZero,
    Mode::Up,
    Mode::Down,
];

pub(crate) fn make(l: Layout, sign: bool, code: u64) -> u64 {
    (sign as u64) << (l.ebits + l.mbits) | code
}

/// Round `mag * 2^q` (an exact non-negative integer times a power of two) into layout `l`.
/// This is the heart of every FPU: keep m+1 significant bits, look at what was shifted out, decide by mode.
fn round_pack(l: Layout, sign: bool, mag: u128, q: i32, mode: Mode) -> u64 {
    if mag == 0 {
        return make(l, sign, 0);
    }
    let m = l.mbits as i32;
    let p = 127 - mag.leading_zeros() as i32; // index of the top set bit
    let e_top = p + q; // exponent of the leading bit
    let mut ulp_exp = e_top.max(l.emin()) - m; // weight of the last kept bit (subnormals share emin's ulp)
    let shift = ulp_exp - q;
    let (mut sig, inexact, cmp_half) = if shift <= 0 {
        (mag << (-shift), false, Ordering::Less)
    } else if shift > p + 2 {
        (0, true, Ordering::Less) // everything shifted out, far below half an ulp
    } else {
        let rem = mag & ((1u128 << shift) - 1);
        let half = 1u128 << (shift - 1);
        (mag >> shift, rem != 0, rem.cmp(&half))
    };
    let round_up = match mode {
        Mode::NearestEven => {
            cmp_half == Ordering::Greater || (cmp_half == Ordering::Equal && sig & 1 == 1)
        }
        Mode::NearestAway => cmp_half != Ordering::Less && inexact,
        Mode::TowardZero => false,
        Mode::Up => inexact && !sign,
        Mode::Down => inexact && sign,
    };
    if round_up {
        sig += 1;
    }
    if sig == 0 {
        return make(l, sign, 0);
    }
    if sig >= 1u128 << (m + 1) {
        sig >>= 1; // carried into a new binade; the dropped bit is 0
        ulp_exp += 1;
    }
    if sig < 1u128 << m {
        return make(l, sign, sig as u64); // subnormal
    }
    let e_field = ulp_exp + m + l.bias();
    if e_field >= l.exp_max_field() as i32 {
        let to_inf = match mode {
            Mode::NearestEven | Mode::NearestAway => true,
            Mode::TowardZero => false,
            Mode::Up => !sign,
            Mode::Down => sign,
        };
        return make(
            l,
            sign,
            if to_inf {
                l.inf_code()
            } else {
                l.inf_code() - 1
            },
        );
    }
    make(
        l,
        sign,
        (e_field as u64) << l.mbits | (sig as u64 & ((1 << m) - 1)),
    )
}

/// finite operand as (signed significand, exponent) with value = sig * 2^exp
fn unpack(l: Layout, p: &Parts) -> (i128, i32) {
    let m = l.mbits as i32;
    let (sig, e) = match p.class {
        Class::Zero => (0, l.emin() - m),
        Class::Subnormal => (p.frac as i128, l.emin() - m),
        _ => (
            ((1u64 << m) | p.frac) as i128,
            p.exp_field as i32 - l.bias() - m,
        ),
    };
    (if p.sign { -sig } else { sig }, e)
}

/// Only for layouts whose whole exponent range fits beside the significand in an i128 (up to 6 exponent bits always does).
pub fn soft_add(l: Layout, a: u64, b: u64, mode: Mode) -> u64 {
    assert!(
        l.exp_max_field() + u64::from(l.mbits) <= 125,
        "soft_add aligns exactly in an i128: {l:?} is too wide"
    );
    let (pa, pb) = (decode(l, a), decode(l, b));
    if pa.class == Class::Nan || pb.class == Class::Nan {
        return l.nan_code();
    }
    match (pa.class, pb.class) {
        (Class::Inf, Class::Inf) => return if pa.sign == pb.sign { a } else { l.nan_code() },
        (Class::Inf, _) => return a,
        (_, Class::Inf) => return b,
        _ => {}
    }
    let ((sa, ea), (sb, eb)) = (unpack(l, &pa), unpack(l, &pb));
    let q = ea.min(eb);
    let total = (sa << (ea - q)) + (sb << (eb - q));
    if total == 0 {
        // exact zero: same signs keep the sign, opposite signs give +0 (or -0 when rounding down)
        let sign = if pa.sign == pb.sign {
            pa.sign
        } else {
            mode == Mode::Down
        };
        return make(l, sign, 0);
    }
    round_pack(l, total < 0, total.unsigned_abs(), q, mode)
}

pub fn soft_mul(l: Layout, a: u64, b: u64, mode: Mode) -> u64 {
    let (pa, pb) = (decode(l, a), decode(l, b));
    let sign = pa.sign ^ pb.sign;
    if pa.class == Class::Nan || pb.class == Class::Nan {
        return l.nan_code();
    }
    let zero = |p: &Parts| p.class == Class::Zero;
    let inf = |p: &Parts| p.class == Class::Inf;
    if (inf(&pa) && zero(&pb)) || (zero(&pa) && inf(&pb)) {
        return l.nan_code();
    }
    if inf(&pa) || inf(&pb) {
        return make(l, sign, l.inf_code());
    }
    let ((sa, ea), (sb, eb)) = (unpack(l, &pa), unpack(l, &pb));
    round_pack(
        l,
        sign,
        (sa.unsigned_abs()) * (sb.unsigned_abs()),
        ea + eb,
        mode,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout::{F16, MINI8, value};

    #[test]
    fn the_directed_modes_bracket_an_inexact_product() {
        // 1.125 * 1.125 = 1.265625 lies between 1.25 and 1.375 in the 1-4-3 minifloat
        let x = 0x39; // 1.125
        assert_eq!(value(MINI8, soft_mul(MINI8, x, x, Mode::Down)), 1.25);
        assert_eq!(value(MINI8, soft_mul(MINI8, x, x, Mode::Up)), 1.375);
        assert_eq!(value(MINI8, soft_mul(MINI8, x, x, Mode::NearestEven)), 1.25);
    }

    #[test]
    fn overflow_goes_to_infinity_or_the_largest_finite_by_mode() {
        let max = F16.inf_code() - 1; // 65504
        assert_eq!(soft_add(F16, max, max, Mode::NearestEven), F16.inf_code());
        assert_eq!(soft_add(F16, max, max, Mode::TowardZero), max);
    }

    #[test]
    fn x_minus_x_is_plus_zero_except_when_rounding_down() {
        let one = 0x3C00;
        let minus_one = 0xBC00;
        assert_eq!(soft_add(F16, one, minus_one, Mode::NearestEven), 0);
        assert_eq!(soft_add(F16, one, minus_one, Mode::Down), 0x8000);
    }
}
