//! Eight interleaved lanes. Value `k` of the column belongs to lane `k % 8` at position `k / 8`. Lane `l`'s `W`-bit values are
//! packed into its own stream of 32-bit words, and the eight streams are interleaved word by word: packed word `8 * j + l` is
//! word `j` of lane `l`. A block holds 256 values and `8 * W` words. One shift therefore extracts value `p` of every lane at
//! once, and the lane loop is a vector operation.

use crate::horizontal::dispatch;
use crate::mask;

pub const LANES: usize = 8;
pub const BLOCK: usize = LANES * 32;

pub struct Packed {
    pub w: u32,
    pub n: usize,
    pub words: Vec<u32>,
}

/// `values` may have any length; it is padded with zeros to a multiple of 256.
pub fn pack(values: &[u32], w: u32) -> Packed {
    let blocks = (values.len() + BLOCK - 1) / BLOCK;
    let mut words = vec![0u32; blocks * LANES * w as usize];
    for (k, &v) in values.iter().enumerate() {
        debug_assert!(w == 32 || v <= mask(w));
        let (b, r) = (k / BLOCK, k % BLOCK);
        let (lane, pos) = (r % LANES, r / LANES);
        let base = b * LANES * w as usize;
        let bit = pos * w as usize;
        let (word, off) = (bit / 32, (bit % 32) as u32);
        words[base + word * LANES + lane] |= v << off;
        if off + w > 32 {
            words[base + (word + 1) * LANES + lane] |= v >> (32 - off);
        }
    }
    Packed { w, n: values.len(), words }
}

#[inline(always)]
fn block<const W: u32>(packed: &[u32], out: &mut [u32], base: u32) {
    for p in 0..32usize {
        let bit = p * W as usize;
        let (word, off) = (bit / 32, (bit % 32) as u32);
        for l in 0..LANES {
            let mut v = packed[word * LANES + l] >> off;
            if off + W > 32 {
                v |= packed[(word + 1) * LANES + l] << (32 - off);
            }
            out[p * LANES + l] = (v & mask(W)).wrapping_add(base);
        }
    }
}

fn unpack_impl<const W: u32>(p: &Packed, base: u32, out: &mut Vec<u32>) {
    let blocks = (p.n + BLOCK - 1) / BLOCK;
    out.clear();
    out.resize(blocks * BLOCK, 0);
    for b in 0..blocks {
        block::<W>(&p.words[b * LANES * W as usize..], &mut out[b * BLOCK..(b + 1) * BLOCK], base);
    }
    out.truncate(p.n);
}

/// Decode and add a frame-of-reference `base` in the same pass.
pub fn unpack(p: &Packed, base: u32, out: &mut Vec<u32>) {
    let w = p.w;
    dispatch!(w, unpack_impl, p, base, out)
}

/// The same decode written with NEON: each step is the 8 lanes in two 4-lane registers. `vshlq_u32` shifts right when the
/// count is negative and left when it is positive; the counts are constants once the per-width loop is unrolled.
#[cfg(target_arch = "aarch64")]
#[inline(always)]
fn block_neon<const W: u32>(packed: &[u32], out: &mut [u32], base: u32) {
    use std::arch::aarch64::*;
    const { assert!(W >= 1 && W <= 32) };
    // The last word read is lane 7 of word `W - 1`; the output is one block. Both are checked once, here.
    let packed = &packed[..LANES * W as usize];
    let out = &mut out[..BLOCK];
    // SAFETY: NEON is part of the AArch64 baseline. For `p < 32`, `word = p * W / 32 < W`, so every load of 4 words
    // starting at `word * 8` or `word * 8 + 4` is inside `packed`; `word + 1` is read only when the value crosses a word
    // boundary, which the last word of a lane never does, so it too is below `W`. Stores write 8 values at `p * 8 < 256`.
    unsafe {
        let (src, dst) = (packed.as_ptr(), out.as_mut_ptr());
        let (keep, add) = (vdupq_n_u32(mask(W)), vdupq_n_u32(base));
        for p in 0..32usize {
            let bit = p * W as usize;
            let (word, off) = (bit / 32, (bit % 32) as i32);
            let right = vdupq_n_s32(-off);
            let mut lo = vshlq_u32(vld1q_u32(src.add(word * LANES)), right);
            let mut hi = vshlq_u32(vld1q_u32(src.add(word * LANES + 4)), right);
            if off as u32 + W > 32 {
                let left = vdupq_n_s32(32 - off);
                lo = vorrq_u32(lo, vshlq_u32(vld1q_u32(src.add((word + 1) * LANES)), left));
                hi = vorrq_u32(hi, vshlq_u32(vld1q_u32(src.add((word + 1) * LANES + 4)), left));
            }
            vst1q_u32(dst.add(p * LANES), vaddq_u32(vandq_u32(lo, keep), add));
            vst1q_u32(dst.add(p * LANES + 4), vaddq_u32(vandq_u32(hi, keep), add));
        }
    }
}

#[cfg(target_arch = "aarch64")]
fn unpack_neon_impl<const W: u32>(p: &Packed, base: u32, out: &mut Vec<u32>) {
    let blocks = p.n.div_ceil(BLOCK);
    out.clear();
    out.resize(blocks * BLOCK, 0);
    for b in 0..blocks {
        block_neon::<W>(&p.words[b * LANES * W as usize..], &mut out[b * BLOCK..(b + 1) * BLOCK], base);
    }
    out.truncate(p.n);
}

/// `unpack` with hand-written NEON.
#[cfg(target_arch = "aarch64")]
pub fn unpack_neon(p: &Packed, base: u32, out: &mut Vec<u32>) {
    let w = p.w;
    dispatch!(w, unpack_neon_impl, p, base, out)
}
