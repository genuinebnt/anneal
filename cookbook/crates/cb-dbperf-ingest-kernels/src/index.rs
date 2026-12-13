//! Structural index of a CSV buffer: the byte positions of every `,` and `\n` that is not inside a quoted field.
//! A `""` inside a quoted field toggles the quote state twice, so it needs no special case.

/// Byte-at-a-time state machine. This is the oracle.
pub fn scalar(buf: &[u8]) -> Vec<u32> {
    let mut out = Vec::new();
    let mut inside = false;
    for (i, &b) in buf.iter().enumerate() {
        match b {
            b'"' => inside = !inside,
            b',' | b'\n' if !inside => out.push(i as u32),
            _ => {}
        }
    }
    out
}

/// Bitmasks of one 64-byte block: bit i is set when byte i is a quote, a comma, a newline.
pub type Masks = (u64, u64, u64);

pub fn classify_portable(b: &[u8; 64]) -> Masks {
    let (mut q, mut c, mut n) = (0u64, 0u64, 0u64);
    for (i, &x) in b.iter().enumerate() {
        q |= ((x == b'"') as u64) << i;
        c |= ((x == b',') as u64) << i;
        n |= ((x == b'\n') as u64) << i;
    }
    (q, c, n)
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2")]
pub unsafe fn classify_avx2(b: &[u8; 64]) -> Masks {
    use std::arch::x86_64::*;
    let lo = _mm256_loadu_si256(b.as_ptr() as *const __m256i);
    let hi = _mm256_loadu_si256(b.as_ptr().add(32) as *const __m256i);
    let m = |ch: u8| {
        let v = _mm256_set1_epi8(ch as i8);
        let a = _mm256_movemask_epi8(_mm256_cmpeq_epi8(lo, v)) as u32 as u64;
        let c = _mm256_movemask_epi8(_mm256_cmpeq_epi8(hi, v)) as u32 as u64;
        a | (c << 32)
    };
    (m(b'"'), m(b','), m(b'\n'))
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx512bw")]
pub unsafe fn classify_avx512(b: &[u8; 64]) -> Masks {
    use std::arch::x86_64::*;
    let v = _mm512_loadu_si512(b.as_ptr() as *const _);
    (
        _mm512_cmpeq_epi8_mask(v, _mm512_set1_epi8(b'"' as i8)),
        _mm512_cmpeq_epi8_mask(v, _mm512_set1_epi8(b',' as i8)),
        _mm512_cmpeq_epi8_mask(v, _mm512_set1_epi8(b'\n' as i8)),
    )
}

/// NEON has no `movemask`. The usual replacement: AND each lane with its bit weight, then three pairwise adds fold 16 lanes into 2 bytes.
#[cfg(target_arch = "aarch64")]
#[target_feature(enable = "neon")]
pub unsafe fn classify_neon(b: &[u8; 64]) -> Masks {
    use std::arch::aarch64::*;
    const W: [u8; 16] = [1, 2, 4, 8, 16, 32, 64, 128, 1, 2, 4, 8, 16, 32, 64, 128];
    let w = vld1q_u8(W.as_ptr());
    let chunk = |ch: u8, k: usize| -> u64 {
        let v = vld1q_u8(b.as_ptr().add(16 * k));
        let m = vandq_u8(vceqq_u8(v, vdupq_n_u8(ch)), w);
        let p = vpaddq_u8(m, m);
        let p = vpaddq_u8(p, p);
        let p = vpaddq_u8(p, p);
        vgetq_lane_u16(vreinterpretq_u16_u8(p), 0) as u64
    };
    let m = |ch: u8| chunk(ch, 0) | chunk(ch, 1) << 16 | chunk(ch, 2) << 32 | chunk(ch, 3) << 48;
    (m(b'"'), m(b','), m(b'\n'))
}

/// Each byte of the mask keeps the bit of its place in its group of 8, so that pairwise adds gather 16 lanes into 16 bits.
#[cfg(target_arch = "aarch64")]
const WEIGHTS: [u8; 16] = [1, 2, 4, 8, 16, 32, 64, 128, 1, 2, 4, 8, 16, 32, 64, 128];

/// Four comparison results (64 lanes, each all ones or all zeros) to one 64-bit mask: AND with the bit weights, then fold
/// the four registers together with pairwise adds. One fold per 64 bytes, where `classify_neon` folds each 16 alone.
#[cfg(target_arch = "aarch64")]
#[inline(always)]
pub(crate) fn bitmask64(m: [std::arch::aarch64::uint8x16_t; 4]) -> u64 {
    use std::arch::aarch64::*;
    // SAFETY: NEON is part of the AArch64 baseline, and `WEIGHTS` is 16 bytes.
    unsafe {
        let w = vld1q_u8(WEIGHTS.as_ptr());
        let a = vpaddq_u8(vandq_u8(m[0], w), vandq_u8(m[1], w));
        let b = vpaddq_u8(vandq_u8(m[2], w), vandq_u8(m[3], w));
        let c = vpaddq_u8(a, b);
        let d = vpaddq_u8(c, c);
        vgetq_lane_u64(vreinterpretq_u64_u8(d), 0)
    }
}

/// `classify_neon` with the fold of `bitmask64`.
#[cfg(target_arch = "aarch64")]
#[inline(always)]
pub fn classify_neon_fold(b: &[u8; 64]) -> Masks {
    use std::arch::aarch64::*;
    // SAFETY: NEON is part of the AArch64 baseline; the four loads read the 64 bytes of `b`.
    unsafe {
        let v = [vld1q_u8(b.as_ptr()), vld1q_u8(b.as_ptr().add(16)), vld1q_u8(b.as_ptr().add(32)), vld1q_u8(b.as_ptr().add(48))];
        let m = |ch: u8| {
            let c = vdupq_n_u8(ch);
            bitmask64([vceqq_u8(v[0], c), vceqq_u8(v[1], c), vceqq_u8(v[2], c), vceqq_u8(v[3], c)])
        };
        (m(b'"'), m(b','), m(b'\n'))
    }
}

/// `None` where there is no NEON.
pub fn neon_fold(buf: &[u8]) -> Option<Vec<u32>> {
    #[cfg(target_arch = "aarch64")]
    return Some(drive(buf, classify_neon_fold));
    #[cfg(not(target_arch = "aarch64"))]
    {
        let _ = buf;
        None
    }
}

/// Bit i of the result is the parity of the set bits at positions 0 to i of `x`: the quote state after each byte.
#[inline(always)]
pub fn prefix_xor(mut x: u64) -> u64 {
    x ^= x << 1;
    x ^= x << 2;
    x ^= x << 4;
    x ^= x << 8;
    x ^= x << 16;
    x ^ (x << 32)
}

/// Walk the buffer in 64-byte blocks, carrying the quote state, and turn each block's structural mask into positions.
#[inline(always)]
fn drive(buf: &[u8], classify: impl Fn(&[u8; 64]) -> Masks) -> Vec<u32> {
    let mut out = Vec::with_capacity(buf.len() / 8);
    let mut carry = 0u64; // all ones while inside a quoted field
    let mut step = |base: usize, b: &[u8; 64], out: &mut Vec<u32>| {
        let (q, c, n) = classify(b);
        let inside = prefix_xor(q) ^ carry;
        carry = ((inside >> 63) & 1).wrapping_neg();
        let mut m = (c | n) & !inside;
        while m != 0 {
            out.push((base + m.trailing_zeros() as usize) as u32);
            m &= m - 1;
        }
    };
    let blocks = buf.chunks_exact(64);
    let rest = blocks.remainder();
    let mut base = 0usize;
    for b in blocks {
        step(base, b.try_into().unwrap(), &mut out);
        base += 64;
    }
    if !rest.is_empty() {
        let mut tail = [0u8; 64]; // zero padding matches nothing
        tail[..rest.len()].copy_from_slice(rest);
        step(base, &tail, &mut out);
    }
    out
}

pub fn portable(buf: &[u8]) -> Vec<u32> {
    drive(buf, classify_portable)
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2")]
unsafe fn avx2_inner(buf: &[u8]) -> Vec<u32> {
    drive(buf, |b| unsafe { classify_avx2(b) })
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx512bw")]
unsafe fn avx512_inner(buf: &[u8]) -> Vec<u32> {
    drive(buf, |b| unsafe { classify_avx512(b) })
}

#[cfg(target_arch = "aarch64")]
#[target_feature(enable = "neon")]
unsafe fn neon_inner(buf: &[u8]) -> Vec<u32> {
    drive(buf, |b| unsafe { classify_neon(b) })
}

/// `None` when this CPU does not have the instruction set.
pub fn avx2(buf: &[u8]) -> Option<Vec<u32>> {
    #[cfg(target_arch = "x86_64")]
    if is_x86_feature_detected!("avx2") {
        // SAFETY: the feature was just detected.
        return Some(unsafe { avx2_inner(buf) });
    }
    let _ = buf;
    None
}

pub fn avx512(buf: &[u8]) -> Option<Vec<u32>> {
    #[cfg(target_arch = "x86_64")]
    if is_x86_feature_detected!("avx512bw") {
        // SAFETY: the feature was just detected.
        return Some(unsafe { avx512_inner(buf) });
    }
    let _ = buf;
    None
}

pub fn neon(buf: &[u8]) -> Option<Vec<u32>> {
    #[cfg(target_arch = "aarch64")]
    if std::arch::is_aarch64_feature_detected!("neon") {
        // SAFETY: the feature was just detected.
        return Some(unsafe { neon_inner(buf) });
    }
    let _ = buf;
    None
}

/// The fastest index this CPU can run.
pub fn best(buf: &[u8]) -> Vec<u32> {
    avx512(buf).or_else(|| avx2(buf)).or_else(|| neon_fold(buf)).unwrap_or_else(|| portable(buf))
}
