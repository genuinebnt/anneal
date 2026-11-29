//! Storage formats. Hand-written converters for f16 (IEEE half) and bf16 (the top 16 bits of an f32), dot products
//! that widen each element to f32, and i8 codes with a per-vector scale, whose integer dot product is exact.

use crate::portable::LANES;

pub(crate) fn f32_to_f16(x: f32) -> u16 {
    let b = x.to_bits();
    let sign = ((b >> 16) & 0x8000) as u16;
    let exp = ((b >> 23) & 0xff) as i32;
    let man = b & 0x7f_ffff;
    if exp == 0xff {
        return sign | 0x7c00 | if man != 0 { 0x200 } else { 0 }; // inf or quiet NaN
    }
    let e = exp - 127 + 15; // rebias
    if e >= 0x1f {
        return sign | 0x7c00; // overflow to infinity
    }
    if e <= 0 {
        // f16 subnormal (or zero): shift the 24-bit significand right, rounding to nearest even.
        if e < -10 {
            return sign;
        }
        let m = man | 0x80_0000;
        let shift = (14 - e) as u32;
        let half = m >> shift;
        let rem = m & ((1u32 << shift) - 1);
        let halfway = 1u32 << (shift - 1);
        let r = half + u32::from(rem > halfway || (rem == halfway && half & 1 == 1));
        return sign | r as u16;
    }
    let mut h = ((e as u32) << 10) | (man >> 13);
    let rem = man & 0x1fff;
    if rem > 0x1000 || (rem == 0x1000 && h & 1 == 1) {
        h += 1; // a carry out of the mantissa correctly bumps the exponent (and may reach infinity)
    }
    sign | h as u16
}
pub(crate) fn f16_to_f32(h: u16) -> f32 {
    let sign = ((h & 0x8000) as u32) << 16;
    let exp = ((h >> 10) & 0x1f) as u32;
    let man = (h & 0x3ff) as u32;
    let bits = if exp == 0 {
        if man == 0 {
            sign
        } else {
            let (mut e, mut m) = (113u32, man); // subnormal: normalise so the leading 1 is implicit
            while m & 0x400 == 0 {
                m <<= 1;
                e -= 1;
            }
            sign | (e << 23) | ((m & 0x3ff) << 13)
        }
    } else if exp == 0x1f {
        sign | 0x7f80_0000 | (man << 13)
    } else {
        sign | ((exp + 112) << 23) | (man << 13)
    };
    f32::from_bits(bits)
}
pub(crate) fn f32_to_bf16(x: f32) -> u16 {
    let b = x.to_bits();
    if x.is_nan() {
        return ((b >> 16) | 0x40) as u16;
    }
    (b.wrapping_add(0x7fff + ((b >> 16) & 1)) >> 16) as u16 // round to nearest even on the dropped 16 bits
}
pub(crate) fn bf16_to_f32(h: u16) -> f32 {
    f32::from_bits((h as u32) << 16)
}
pub(crate) fn dot_f16(a: &[u16], b: &[u16]) -> f32 {
    let mut lanes = [0.0f32; LANES];
    let (ca, cb) = (a.chunks_exact(LANES), b.chunks_exact(LANES));
    let (ra, rb) = (ca.remainder(), cb.remainder());
    for (x, y) in ca.zip(cb) {
        for l in 0..LANES {
            lanes[l] += f16_to_f32(x[l]) * f16_to_f32(y[l]); // widen per element: the memory read is half the size
        }
    }
    let tail: f32 = ra
        .iter()
        .zip(rb)
        .map(|(x, y)| f16_to_f32(*x) * f16_to_f32(*y))
        .sum();
    lanes.iter().sum::<f32>() + tail
}
pub(crate) fn dot_bf16(a: &[u16], b: &[u16]) -> f32 {
    let mut lanes = [0.0f32; LANES];
    let (ca, cb) = (a.chunks_exact(LANES), b.chunks_exact(LANES));
    let (ra, rb) = (ca.remainder(), cb.remainder());
    for (x, y) in ca.zip(cb) {
        for l in 0..LANES {
            lanes[l] += bf16_to_f32(x[l]) * bf16_to_f32(y[l]);
        }
    }
    let tail: f32 = ra
        .iter()
        .zip(rb)
        .map(|(x, y)| bf16_to_f32(*x) * bf16_to_f32(*y))
        .sum();
    lanes.iter().sum::<f32>() + tail
}

/// i8 vector with its dequantisation scale: x ~ scale * q.
pub(crate) struct QVec {
    pub(crate) q: Vec<i8>,
    pub(crate) scale: f32,
}
pub(crate) fn quantize_i8(x: &[f32]) -> QVec {
    let m = x.iter().fold(0.0f32, |m, v| m.max(v.abs()));
    let scale = if m == 0.0 { 1.0 } else { m / 127.0 };
    QVec {
        q: x.iter()
            .map(|v| (v / scale).round().clamp(-127.0, 127.0) as i8)
            .collect(),
        scale,
    }
}

/// Integer dot, i32 accumulators: exact as long as dim * 127 * 127 < 2^31 (dim < 133k).
pub(crate) fn dot_i8(a: &[i8], b: &[i8]) -> i32 {
    let mut lanes = [0i32; 16];
    let (ca, cb) = (a.chunks_exact(16), b.chunks_exact(16));
    let (ra, rb) = (ca.remainder(), cb.remainder());
    for (x, y) in ca.zip(cb) {
        for l in 0..16 {
            lanes[l] += x[l] as i32 * y[l] as i32; // LLVM maps this to widening multiply-add (pmaddwd / sdot-like)
        }
    }
    lanes.iter().sum::<i32>()
        + ra.iter()
            .zip(rb)
            .map(|(x, y)| *x as i32 * *y as i32)
            .sum::<i32>()
}
pub(crate) fn l2_i8(a: &[i8], b: &[i8]) -> i32 {
    a.iter()
        .zip(b)
        .map(|(x, y)| (*x as i32 - *y as i32).pow(2))
        .sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_half_and_bfloat_bit_patterns() {
        assert_eq!(f32_to_f16(1.0), 0x3c00);
        assert_eq!(f32_to_f16(-2.0), 0xc000);
        assert_eq!(f32_to_f16(65504.0), 0x7bff, "the largest finite half");
        assert_eq!(f32_to_f16(1e-9), 0, "below the smallest subnormal: zero");
        assert_eq!(
            f16_to_f32(0x0001),
            2f32.powi(-24),
            "the smallest subnormal half"
        );
        assert_eq!(f32_to_bf16(1.0), 0x3f80);
        assert!(bf16_to_f32(f32_to_bf16(f32::NAN)).is_nan());
    }

    #[test]
    fn i8_codes_use_the_full_range_and_a_zero_vector_keeps_scale_one() {
        let q = quantize_i8(&[0.5, -1.0, 0.25]);
        assert_eq!(q.q, vec![64, -127, 32]);
        assert_eq!(quantize_i8(&[0.0; 4]).scale, 1.0);
        assert_eq!(dot_i8(&[127; 40], &[-127; 40]), -40 * 127 * 127);
        assert_eq!(l2_i8(&[1, 2, 3], &[3, 2, 1]), 8);
    }
}
