//! x86_64 kernels with AVX2 and FMA intrinsics, picked at run time with `is_x86_feature_detected!`. The whole body of
//! each kernel is one unsafe region (SAFETY comments inside); per-call unsafe blocks would only add noise. The safe
//! wrappers check the CPU again (a cached atomic load), so they are sound for any caller.

#![allow(unsafe_op_in_unsafe_fn)]

use std::arch::x86_64::*;

#[target_feature(enable = "avx2,fma")]
unsafe fn hsum(v: __m256) -> f32 {
    let s = _mm_add_ps(_mm256_castps256_ps128(v), _mm256_extractf128_ps(v, 1));
    let s = _mm_add_ps(s, _mm_movehl_ps(s, s));
    let s = _mm_add_ss(s, _mm_shuffle_ps(s, s, 1));
    _mm_cvtss_f32(s)
}

#[target_feature(enable = "avx2,fma")]
unsafe fn dot_impl(a: &[f32], b: &[f32]) -> f32 {
    let n = a.len();
    let (pa, pb) = (a.as_ptr(), b.as_ptr());
    let (mut s0, mut s1) = (_mm256_setzero_ps(), _mm256_setzero_ps());
    let mut i = 0;
    // SAFETY: every load reads 8 floats at offset i with i + 16 <= n (or i + 8 <= n), inside both slices.
    while i + 16 <= n {
        s0 = _mm256_fmadd_ps(_mm256_loadu_ps(pa.add(i)), _mm256_loadu_ps(pb.add(i)), s0);
        s1 = _mm256_fmadd_ps(
            _mm256_loadu_ps(pa.add(i + 8)),
            _mm256_loadu_ps(pb.add(i + 8)),
            s1,
        );
        i += 16;
    }
    if i + 8 <= n {
        s0 = _mm256_fmadd_ps(_mm256_loadu_ps(pa.add(i)), _mm256_loadu_ps(pb.add(i)), s0);
        i += 8;
    }
    let mut r = hsum(_mm256_add_ps(s0, s1));
    while i < n {
        r += a[i] * b[i];
        i += 1;
    }
    r
}

#[target_feature(enable = "avx2,fma")]
unsafe fn l2_impl(a: &[f32], b: &[f32]) -> f32 {
    let n = a.len();
    let (pa, pb) = (a.as_ptr(), b.as_ptr());
    let (mut s0, mut s1) = (_mm256_setzero_ps(), _mm256_setzero_ps());
    let mut i = 0;
    // SAFETY: same bounds argument as dot_impl.
    while i + 16 <= n {
        let d0 = _mm256_sub_ps(_mm256_loadu_ps(pa.add(i)), _mm256_loadu_ps(pb.add(i)));
        let d1 = _mm256_sub_ps(
            _mm256_loadu_ps(pa.add(i + 8)),
            _mm256_loadu_ps(pb.add(i + 8)),
        );
        s0 = _mm256_fmadd_ps(d0, d0, s0);
        s1 = _mm256_fmadd_ps(d1, d1, s1);
        i += 16;
    }
    if i + 8 <= n {
        let d = _mm256_sub_ps(_mm256_loadu_ps(pa.add(i)), _mm256_loadu_ps(pb.add(i)));
        s0 = _mm256_fmadd_ps(d, d, s0);
        i += 8;
    }
    let mut r = hsum(_mm256_add_ps(s0, s1));
    while i < n {
        let d = a[i] - b[i];
        r += d * d;
        i += 1;
    }
    r
}
pub(crate) fn available() -> bool {
    is_x86_feature_detected!("avx2") && is_x86_feature_detected!("fma")
}
// Safe wrappers re-check the CPU (a cached atomic load), so they are sound for any caller.
pub(crate) fn dot(a: &[f32], b: &[f32]) -> f32 {
    assert!(available() && a.len() == b.len());
    // SAFETY: AVX2+FMA verified just above; equal lengths asserted.
    unsafe { dot_impl(a, b) }
}
pub(crate) fn l2(a: &[f32], b: &[f32]) -> f32 {
    assert!(available() && a.len() == b.len());
    // SAFETY: as above.
    unsafe { l2_impl(a, b) }
}

#[target_feature(enable = "popcnt")]
unsafe fn ham_impl(a: &[u8], b: &[u8]) -> u32 {
    let mut total = 0u32;
    let (ca, cb) = (a.chunks_exact(8), b.chunks_exact(8));
    let (ra, rb) = (ca.remainder(), cb.remainder());
    for (x, y) in ca.zip(cb) {
        let w =
            u64::from_le_bytes(x.try_into().unwrap()) ^ u64::from_le_bytes(y.try_into().unwrap());
        total += w.count_ones(); // compiles to the POPCNT instruction under this target_feature
    }
    for (x, y) in ra.iter().zip(rb) {
        total += (x ^ y).count_ones();
    }
    total
}
pub(crate) fn hamming(a: &[u8], b: &[u8]) -> u32 {
    assert!(is_x86_feature_detected!("popcnt") && a.len() == b.len());
    // SAFETY: popcnt verified above.
    unsafe { ham_impl(a, b) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn avx2_matches_the_scalar_kernels_for_every_tail_length() {
        if !available() {
            return; // an old CPU: dispatch never picks these kernels
        }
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
