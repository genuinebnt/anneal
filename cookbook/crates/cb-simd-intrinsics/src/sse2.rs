//! x86_64 SSE2 kernels. SSE2 is part of the x86_64 baseline. `lib.rs` compiles this module only on
//! `target_arch = "x86_64"`.
use std::arch::x86_64::*;
// sum_u32, sum_f32, dot_f32 and popcount have no SSE2 version here (popcount wants SSSE3 pshufb or POPCNT): sse2_table() uses the portable ones.

#[inline]
#[target_feature(enable = "sse2")]
fn ld<const N: usize>(b: &[u8; N], i: usize) -> __m128i {
    assert!(i + 16 <= N);
    // SAFETY: the assert proves bytes i..i+16 are inside the array; `loadu` has no alignment requirement.
    unsafe { _mm_loadu_si128(b.as_ptr().add(i) as *const __m128i) }
}
#[inline]
#[target_feature(enable = "sse2")]
fn hsum_u64x2(v: __m128i) -> u64 {
    (_mm_cvtsi128_si64(v) as u64).wrapping_add(_mm_cvtsi128_si64(_mm_unpackhi_epi64(v, v)) as u64)
}
#[target_feature(enable = "sse2")]
pub fn sum_u8(a: &[u8]) -> u64 {
    let (ch, tail) = a.as_chunks::<16>();
    let z = _mm_setzero_si128();
    let mut acc = z;
    for c in ch {
        acc = _mm_add_epi64(acc, _mm_sad_epu8(ld(c, 0), z)); // SAD vs 0 = horizontal sum of 8 bytes into a u64 lane
    }
    hsum_u64x2(acc) + super::scalar::sum_u8(tail)
}
#[target_feature(enable = "sse2")]
pub fn max_u8(a: &[u8]) -> u8 {
    let (ch, tail) = a.as_chunks::<16>();
    let mut v = _mm_setzero_si128();
    for c in ch {
        v = _mm_max_epu8(v, ld(c, 0));
    }
    v = _mm_max_epu8(v, _mm_srli_si128::<8>(v));
    v = _mm_max_epu8(v, _mm_srli_si128::<4>(v));
    v = _mm_max_epu8(v, _mm_srli_si128::<2>(v));
    v = _mm_max_epu8(v, _mm_srli_si128::<1>(v));
    (_mm_cvtsi128_si32(v) as u8).max(super::scalar::max_u8(tail))
}
#[target_feature(enable = "sse2")]
pub fn find_byte(h: &[u8], n: u8) -> Option<usize> {
    let nv = _mm_set1_epi8(n as i8);
    let (blocks, rest) = h.as_chunks::<64>();
    for (bi, b) in blocks.iter().enumerate() {
        let m = [0, 16, 32, 48].map(|o| _mm_cmpeq_epi8(ld(b, o), nv));
        if _mm_movemask_epi8(_mm_or_si128(
            _mm_or_si128(m[0], m[1]),
            _mm_or_si128(m[2], m[3]),
        )) != 0
        {
            for (j, mj) in m.iter().enumerate() {
                let mask = _mm_movemask_epi8(*mj) as u32;
                if mask != 0 {
                    return Some(bi * 64 + j * 16 + mask.trailing_zeros() as usize);
                }
            }
        }
    }
    let base = blocks.len() * 64;
    let (c16, tail) = rest.as_chunks::<16>();
    for (i, c) in c16.iter().enumerate() {
        let mask = _mm_movemask_epi8(_mm_cmpeq_epi8(ld(c, 0), nv)) as u32;
        if mask != 0 {
            return Some(base + i * 16 + mask.trailing_zeros() as usize);
        }
    }
    super::scalar::find_byte(tail, n).map(|p| base + c16.len() * 16 + p)
}
#[target_feature(enable = "sse2")]
pub fn count_byte(h: &[u8], n: u8) -> usize {
    let nv = _mm_set1_epi8(n as i8);
    let z = _mm_setzero_si128();
    let (ch, tail) = h.as_chunks::<16>();
    let mut total = 0u64;
    for blk in ch.chunks(255) {
        let mut acc = z;
        for c in blk {
            acc = _mm_sub_epi8(acc, _mm_cmpeq_epi8(ld(c, 0), nv));
        }
        total += hsum_u64x2(_mm_sad_epu8(acc, z));
    }
    total as usize + super::scalar::count_byte(tail, n)
}
#[target_feature(enable = "sse2")]
pub fn ascii_prefix(a: &[u8]) -> usize {
    let (ch, tail) = a.as_chunks::<32>();
    for (i, c) in ch.iter().enumerate() {
        // movemask collects the top bit of every byte: non-zero <=> some byte >= 0x80. No compare needed.
        if _mm_movemask_epi8(_mm_or_si128(ld(c, 0), ld(c, 16))) != 0 {
            return i * 32 + super::scalar::ascii_prefix(c);
        }
    }
    ch.len() * 32 + super::scalar::ascii_prefix(tail)
}
#[target_feature(enable = "sse2")]
pub fn sat_add(a: &[u8], b: &[u8], out: &mut [u8]) {
    assert!(a.len() == b.len() && a.len() == out.len());
    let (ca, ta) = a.as_chunks::<16>();
    let (cb, tb) = b.as_chunks::<16>();
    let (co, to) = out.as_chunks_mut::<16>();
    for ((x, y), o) in ca.iter().zip(cb).zip(co.iter_mut()) {
        let r = _mm_adds_epu8(ld(x, 0), ld(y, 0));
        // SAFETY: `o` is a &mut [u8; 16]; `storeu` needs no alignment.
        unsafe { _mm_storeu_si128(o.as_mut_ptr() as *mut __m128i, r) };
    }
    super::scalar::sat_add(ta, tb, to);
}
