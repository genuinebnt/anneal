//! aarch64 kernels with NEON intrinsics. NEON is part of the aarch64 baseline, so there is no run-time detection.
//! As in `x86.rs`, the whole body of each kernel is one unsafe region, and the safe wrappers check the lengths.

#![allow(unsafe_op_in_unsafe_fn)]
#![allow(clippy::needless_range_loop)] // the lane loops index several arrays by lane number, on purpose

use std::arch::aarch64::*;

#[target_feature(enable = "neon")]
unsafe fn dot_impl(a: &[f32], b: &[f32]) -> f32 {
    let n = a.len();
    let (pa, pb) = (a.as_ptr(), b.as_ptr());
    let mut s = [vdupq_n_f32(0.0); 4];
    let mut i = 0;
    // SAFETY: each iteration loads 4 floats at i, i+4, i+8, i+12 with i + 16 <= n, inside both slices.
    while i + 16 <= n {
        for j in 0..4 {
            s[j] = vfmaq_f32(
                s[j],
                vld1q_f32(pa.add(i + 4 * j)),
                vld1q_f32(pb.add(i + 4 * j)),
            );
        }
        i += 16;
    }
    while i + 4 <= n {
        s[0] = vfmaq_f32(s[0], vld1q_f32(pa.add(i)), vld1q_f32(pb.add(i)));
        i += 4;
    }
    let mut r = vaddvq_f32(vaddq_f32(vaddq_f32(s[0], s[1]), vaddq_f32(s[2], s[3])));
    while i < n {
        r += a[i] * b[i];
        i += 1;
    }
    r
}

#[target_feature(enable = "neon")]
unsafe fn l2_impl(a: &[f32], b: &[f32]) -> f32 {
    let n = a.len();
    let (pa, pb) = (a.as_ptr(), b.as_ptr());
    let mut s = [vdupq_n_f32(0.0); 4];
    let mut i = 0;
    // SAFETY: same bounds argument as dot_impl.
    while i + 16 <= n {
        for j in 0..4 {
            let d = vsubq_f32(vld1q_f32(pa.add(i + 4 * j)), vld1q_f32(pb.add(i + 4 * j)));
            s[j] = vfmaq_f32(s[j], d, d);
        }
        i += 16;
    }
    while i + 4 <= n {
        let d = vsubq_f32(vld1q_f32(pa.add(i)), vld1q_f32(pb.add(i)));
        s[0] = vfmaq_f32(s[0], d, d);
        i += 4;
    }
    let mut r = vaddvq_f32(vaddq_f32(vaddq_f32(s[0], s[1]), vaddq_f32(s[2], s[3])));
    while i < n {
        let d = a[i] - b[i];
        r += d * d;
        i += 1;
    }
    r
}

#[target_feature(enable = "neon")]
unsafe fn ham_impl(a: &[u8], b: &[u8]) -> u32 {
    let n = a.len();
    let (pa, pb) = (a.as_ptr(), b.as_ptr());
    let mut total = 0u32;
    let mut i = 0;
    // SAFETY: loads 16 bytes at i with i + 16 <= n. vcntq_u8 = per-byte popcount, vaddvq_u8 sums 16 bytes (max 128, fits u8).
    while i + 16 <= n {
        let x = veorq_u8(vld1q_u8(pa.add(i)), vld1q_u8(pb.add(i)));
        total += vaddvq_u8(vcntq_u8(x)) as u32;
        i += 16;
    }
    while i < n {
        total += (a[i] ^ b[i]).count_ones();
        i += 1;
    }
    total
}
pub(crate) fn dot(a: &[f32], b: &[f32]) -> f32 {
    assert_eq!(a.len(), b.len());
    // SAFETY: NEON is part of the aarch64 baseline; equal lengths asserted.
    unsafe { dot_impl(a, b) }
}
pub(crate) fn l2(a: &[f32], b: &[f32]) -> f32 {
    assert_eq!(a.len(), b.len());
    // SAFETY: as above.
    unsafe { l2_impl(a, b) }
}
pub(crate) fn hamming(a: &[u8], b: &[u8]) -> u32 {
    assert_eq!(a.len(), b.len());
    // SAFETY: as above.
    unsafe { ham_impl(a, b) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn neon_matches_the_scalar_kernels_for_every_tail_length() {
        for n in 0..40 {
            let a: Vec<f32> = (0..n).map(|i| (i % 5) as f32).collect();
            let b: Vec<f32> = (0..n).map(|i| (i % 3) as f32 - 1.0).collect();
            assert_eq!(dot(&a, &b), crate::portable::dot_scalar(&a, &b), "n = {n}");
            assert_eq!(l2(&a, &b), crate::portable::l2_scalar(&a, &b), "n = {n}");
            let (x, y): (Vec<u8>, Vec<u8>) = (
                (0..n as u8).collect(),
                (0..n as u8).map(|i| i * 3).collect(),
            );
            assert_eq!(
                hamming(&x, &y),
                crate::portable::hamming_scalar(&x, &y),
                "n = {n}"
            );
        }
    }
}
