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
