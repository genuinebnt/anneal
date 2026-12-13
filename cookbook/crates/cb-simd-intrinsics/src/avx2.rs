//! x86_64 AVX2 (+FMA) kernels, chosen at run time. `lib.rs` compiles this module only on `target_arch = "x86_64"`.
//!
//! Every fn here is `#[target_feature(enable = ...)]`: it may only be CALLED after `is_x86_feature_detected!` said yes.
use std::arch::x86_64::*;

#[inline]
#[target_feature(enable = "avx2")]
fn ld<const N: usize>(b: &[u8; N], i: usize) -> __m256i {
    assert!(i + 32 <= N);
    // SAFETY: the assert proves bytes i..i+32 are inside the array; `loadu` has no alignment requirement.
    unsafe { _mm256_loadu_si256(b.as_ptr().add(i) as *const __m256i) }
}
#[inline]
#[target_feature(enable = "avx2")]
fn hsum_u64x4(v: __m256i) -> u64 {
    let s = _mm_add_epi64(_mm256_castsi256_si128(v), _mm256_extracti128_si256::<1>(v));
    (_mm_cvtsi128_si64(s) as u64).wrapping_add(_mm_cvtsi128_si64(_mm_unpackhi_epi64(s, s)) as u64)
}
#[inline]
#[target_feature(enable = "avx")]
fn hsum_ps(v: __m256) -> f32 {
    let s = _mm_add_ps(_mm256_castps256_ps128(v), _mm256_extractf128_ps::<1>(v));
    let s = _mm_add_ps(s, _mm_movehl_ps(s, s));
    _mm_cvtss_f32(_mm_add_ss(s, _mm_shuffle_ps::<0x55>(s, s)))
}

#[target_feature(enable = "avx2")]
pub fn sum_u8(a: &[u8]) -> u64 {
    let (ch, tail) = a.as_chunks::<32>();
    let z = _mm256_setzero_si256();
    let mut acc = z;
    for c in ch {
        acc = _mm256_add_epi64(acc, _mm256_sad_epu8(ld(c, 0), z));
    }
    hsum_u64x4(acc) + super::scalar::sum_u8(tail)
}
#[target_feature(enable = "avx2")]
pub fn sum_u32(a: &[u32]) -> u64 {
    let (ch, tail) = a.as_chunks::<8>();
    let z = _mm256_setzero_si256();
    let mut acc = z;
    for c in ch {
        // SAFETY: `c` is a &[u32; 8] = 32 readable bytes; `loadu` needs no alignment.
        let v = unsafe { _mm256_loadu_si256(c.as_ptr() as *const __m256i) };
        // interleave with zero = zero-extend u32 -> u64 (lane order is irrelevant for a sum)
        acc = _mm256_add_epi64(acc, _mm256_unpacklo_epi32(v, z));
        acc = _mm256_add_epi64(acc, _mm256_unpackhi_epi32(v, z));
    }
    hsum_u64x4(acc) + super::scalar::sum_u32(tail)
}
#[target_feature(enable = "avx2")]
fn ld_f32(b: &[f32; 32], i: usize) -> __m256 {
    assert!(i + 8 <= 32);
    // SAFETY: floats i..i+8 are inside the array; `loadu_ps` needs no alignment.
    unsafe { _mm256_loadu_ps(b.as_ptr().add(i)) }
}
#[target_feature(enable = "avx2")]
#[allow(clippy::needless_range_loop)] // the loop index picks the same lane in several fixed-size blocks at once
pub fn sum_f32(a: &[f32]) -> f32 {
    let (ch, tail) = a.as_chunks::<32>();
    let mut acc = [_mm256_setzero_ps(); 4];
    for c in ch {
        for k in 0..4 {
            acc[k] = _mm256_add_ps(acc[k], ld_f32(c, 8 * k));
        }
    }
    let s = _mm256_add_ps(_mm256_add_ps(acc[0], acc[1]), _mm256_add_ps(acc[2], acc[3]));
    hsum_ps(s) + super::scalar::sum_f32(tail)
}
#[target_feature(enable = "avx2,fma")]
#[allow(clippy::needless_range_loop)] // the loop index picks the same lane in several fixed-size blocks at once
pub fn dot_f32(a: &[f32], b: &[f32]) -> f32 {
    assert_eq!(a.len(), b.len());
    let (ca, ta) = a.as_chunks::<32>();
    let (cb, tb) = b.as_chunks::<32>();
    let mut acc = [_mm256_setzero_ps(); 4];
    for (x, y) in ca.iter().zip(cb) {
        for k in 0..4 {
            acc[k] = _mm256_fmadd_ps(ld_f32(x, 8 * k), ld_f32(y, 8 * k), acc[k]);
        }
    }
    let s = _mm256_add_ps(_mm256_add_ps(acc[0], acc[1]), _mm256_add_ps(acc[2], acc[3]));
    hsum_ps(s) + super::scalar::dot_f32(ta, tb)
}
#[target_feature(enable = "avx2")]
pub fn max_u8(a: &[u8]) -> u8 {
    let (ch, tail) = a.as_chunks::<32>();
    let mut v = _mm256_setzero_si256();
    for c in ch {
        v = _mm256_max_epu8(v, ld(c, 0));
    }
    let mut s = _mm_max_epu8(_mm256_castsi256_si128(v), _mm256_extracti128_si256::<1>(v));
    s = _mm_max_epu8(s, _mm_srli_si128::<8>(s));
    s = _mm_max_epu8(s, _mm_srli_si128::<4>(s));
    s = _mm_max_epu8(s, _mm_srli_si128::<2>(s));
    s = _mm_max_epu8(s, _mm_srli_si128::<1>(s));
    (_mm_cvtsi128_si32(s) as u8).max(super::scalar::max_u8(tail))
}
#[target_feature(enable = "avx2")]
pub fn find_byte(h: &[u8], n: u8) -> Option<usize> {
    let nv = _mm256_set1_epi8(n as i8);
    let (blocks, rest) = h.as_chunks::<64>();
    for (bi, b) in blocks.iter().enumerate() {
        let m0 = _mm256_cmpeq_epi8(ld(b, 0), nv);
        let m1 = _mm256_cmpeq_epi8(ld(b, 32), nv);
        if _mm256_movemask_epi8(_mm256_or_si256(m0, m1)) != 0 {
            let a = _mm256_movemask_epi8(m0) as u32;
            if a != 0 {
                return Some(bi * 64 + a.trailing_zeros() as usize);
            }
            return Some(
                bi * 64 + 32 + (_mm256_movemask_epi8(m1) as u32).trailing_zeros() as usize,
            );
        }
    }
    let base = blocks.len() * 64;
    let (c32, tail) = rest.as_chunks::<32>();
    for (i, c) in c32.iter().enumerate() {
        let mask = _mm256_movemask_epi8(_mm256_cmpeq_epi8(ld(c, 0), nv)) as u32;
        if mask != 0 {
            return Some(base + i * 32 + mask.trailing_zeros() as usize);
        }
    }
    super::scalar::find_byte(tail, n).map(|p| base + c32.len() * 32 + p)
}
#[target_feature(enable = "avx2")]
pub fn count_byte(h: &[u8], n: u8) -> usize {
    let nv = _mm256_set1_epi8(n as i8);
    let z = _mm256_setzero_si256();
    let (ch, tail) = h.as_chunks::<32>();
    let mut total = 0u64;
    for blk in ch.chunks(255) {
        let mut acc = z;
        for c in blk {
            acc = _mm256_sub_epi8(acc, _mm256_cmpeq_epi8(ld(c, 0), nv));
        }
        total += hsum_u64x4(_mm256_sad_epu8(acc, z));
    }
    total as usize + super::scalar::count_byte(tail, n)
}
#[target_feature(enable = "avx2")]
pub fn ascii_prefix(a: &[u8]) -> usize {
    let (ch, tail) = a.as_chunks::<64>();
    for (i, c) in ch.iter().enumerate() {
        if _mm256_movemask_epi8(_mm256_or_si256(ld(c, 0), ld(c, 32))) != 0 {
            return i * 64 + super::scalar::ascii_prefix(c);
        }
    }
    ch.len() * 64 + super::scalar::ascii_prefix(tail)
}
#[target_feature(enable = "avx2")]
pub fn popcount(a: &[u8]) -> u64 {
    let (ch, tail) = a.as_chunks::<32>();
    // nibble lookup table: popcount of 0..15, replicated in both 128-bit lanes because vpshufb works per lane
    let lut = _mm256_setr_epi8(
        0, 1, 1, 2, 1, 2, 2, 3, 1, 2, 2, 3, 2, 3, 3, 4, 0, 1, 1, 2, 1, 2, 2, 3, 1, 2, 2, 3, 2, 3,
        3, 4,
    );
    let low = _mm256_set1_epi8(0x0f);
    let z = _mm256_setzero_si256();
    let mut acc = z;
    for c in ch {
        let v = ld(c, 0);
        let lo = _mm256_and_si256(v, low);
        let hi = _mm256_and_si256(_mm256_srli_epi16::<4>(v), low);
        let cnt = _mm256_add_epi8(_mm256_shuffle_epi8(lut, lo), _mm256_shuffle_epi8(lut, hi)); // <= 8 per byte
        acc = _mm256_add_epi64(acc, _mm256_sad_epu8(cnt, z));
    }
    hsum_u64x4(acc) + super::scalar::popcount(tail)
}
#[target_feature(enable = "avx2")]
pub fn sat_add(a: &[u8], b: &[u8], out: &mut [u8]) {
    assert!(a.len() == b.len() && a.len() == out.len());
    let (ca, ta) = a.as_chunks::<32>();
    let (cb, tb) = b.as_chunks::<32>();
    let (co, to) = out.as_chunks_mut::<32>();
    for ((x, y), o) in ca.iter().zip(cb).zip(co.iter_mut()) {
        let r = _mm256_adds_epu8(ld(x, 0), ld(y, 0));
        // SAFETY: `o` is a &mut [u8; 32]; `storeu` needs no alignment.
        unsafe { _mm256_storeu_si256(o.as_mut_ptr() as *mut __m256i, r) };
    }
    super::scalar::sat_add(ta, tb, to);
}
