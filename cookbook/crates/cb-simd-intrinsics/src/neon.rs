//! AArch64 NEON kernels. NEON (ASIMD) is mandatory on AArch64, so there is nothing to detect. `lib.rs` compiles this
//! module only on `target_arch = "aarch64"`.
use std::arch::aarch64::*;

/// Unaligned 16-byte load at byte offset `i` of a fixed-size block.
#[inline]
#[target_feature(enable = "neon")]
fn ld<const N: usize>(b: &[u8; N], i: usize) -> uint8x16_t {
    assert!(i + 16 <= N);
    // SAFETY: the assert proves bytes i..i+16 lie inside the borrowed array; vld1q_u8 has no alignment requirement.
    unsafe { vld1q_u8(b.as_ptr().add(i)) }
}
#[inline]
#[target_feature(enable = "neon")]
fn ld_f32(b: &[f32; 16], i: usize) -> float32x4_t {
    assert!(i + 4 <= 16);
    // SAFETY: floats i..i+4 are inside the array; vld1q_f32 needs only element alignment, which a `&[f32]` guarantees.
    unsafe { vld1q_f32(b.as_ptr().add(i)) }
}
/// movemask emulation: 16 compare bytes (0x00/0xFF) -> u64 with 4 bits per input byte. First hit = tz / 4.
///
/// # Safety
///
/// The CPU must have NEON. Every AArch64 CPU does, but a `#[target_feature]` fn is still `unsafe` to call from code
/// that does not enable the feature itself (the binary's demo calls it this way).
#[inline]
#[target_feature(enable = "neon")]
pub fn nibble_mask(m: uint8x16_t) -> u64 {
    vget_lane_u64::<0>(vreinterpret_u64_u8(vshrn_n_u16::<4>(vreinterpretq_u16_u8(
        m,
    ))))
}

#[target_feature(enable = "neon")]
#[allow(clippy::needless_range_loop)] // the loop index picks the same lane in several fixed-size blocks at once
pub fn sum_u8(a: &[u8]) -> u64 {
    // 4 independent accumulators: one chain would be limited by the 3-4 cycle latency of vpadalq, not by memory.
    let (ch, tail) = a.as_chunks::<64>();
    let mut total = 0u64;
    for blk in ch.chunks(64) {
        // vpadalq_u8 adds adjacent byte pairs into u16 lanes: <= 510 per block, 64 blocks <= 32640 < 65536.
        let mut acc = [vdupq_n_u16(0); 4];
        for c in blk {
            for k in 0..4 {
                acc[k] = vpadalq_u8(acc[k], ld(c, 16 * k));
            }
        }
        total += acc.iter().map(|&x| vaddlvq_u16(x) as u64).sum::<u64>();
    }
    total + super::scalar::sum_u8(tail)
}
#[target_feature(enable = "neon")]
#[allow(clippy::needless_range_loop)] // the loop index picks the same lane in several fixed-size blocks at once
pub fn sum_u32(a: &[u32]) -> u64 {
    let (ch, tail) = a.as_chunks::<16>();
    let mut acc = [vdupq_n_u64(0); 4];
    for c in ch {
        for k in 0..4 {
            // SAFETY: `c` is a &[u32; 16] and k < 4, so elements 4k..4k+4 are in bounds and element-aligned.
            acc[k] = vpadalq_u32(acc[k], unsafe { vld1q_u32(c.as_ptr().add(4 * k)) });
        }
    }
    acc.iter().map(|&x| vaddvq_u64(x)).sum::<u64>() + super::scalar::sum_u32(tail)
}
#[target_feature(enable = "neon")]
#[allow(clippy::needless_range_loop)] // the loop index picks the same lane in several fixed-size blocks at once
pub fn sum_f32(a: &[f32]) -> f32 {
    let (ch, tail) = a.as_chunks::<16>();
    let mut acc = [vdupq_n_f32(0.0); 4]; // 4 independent chains hide the 3-4 cycle add latency
    for c in ch {
        for k in 0..4 {
            acc[k] = vaddq_f32(acc[k], ld_f32(c, 4 * k));
        }
    }
    let s = vaddq_f32(vaddq_f32(acc[0], acc[1]), vaddq_f32(acc[2], acc[3]));
    vaddvq_f32(s) + super::scalar::sum_f32(tail)
}
#[target_feature(enable = "neon")]
#[allow(clippy::needless_range_loop)] // the loop index picks the same lane in several fixed-size blocks at once
pub fn dot_f32(a: &[f32], b: &[f32]) -> f32 {
    assert_eq!(a.len(), b.len());
    let (ca, ta) = a.as_chunks::<16>();
    let (cb, tb) = b.as_chunks::<16>();
    let mut acc = [vdupq_n_f32(0.0); 4];
    for (x, y) in ca.iter().zip(cb) {
        for k in 0..4 {
            acc[k] = vfmaq_f32(acc[k], ld_f32(x, 4 * k), ld_f32(y, 4 * k)); // fused multiply-add
        }
    }
    let s = vaddq_f32(vaddq_f32(acc[0], acc[1]), vaddq_f32(acc[2], acc[3]));
    vaddvq_f32(s) + super::scalar::dot_f32(ta, tb)
}
#[target_feature(enable = "neon")]
#[allow(clippy::needless_range_loop)] // the loop index picks the same lane in several fixed-size blocks at once
pub fn max_u8(a: &[u8]) -> u8 {
    let (ch, tail) = a.as_chunks::<64>();
    let mut acc = [vdupq_n_u8(0); 4];
    for c in ch {
        for k in 0..4 {
            acc[k] = vmaxq_u8(acc[k], ld(c, 16 * k));
        }
    }
    let m = vmaxq_u8(vmaxq_u8(acc[0], acc[1]), vmaxq_u8(acc[2], acc[3]));
    vmaxvq_u8(m).max(super::scalar::max_u8(tail))
}
#[target_feature(enable = "neon")]
pub fn find_byte(h: &[u8], n: u8) -> Option<usize> {
    let nv = vdupq_n_u8(n);
    let (blocks, rest) = h.as_chunks::<64>();
    for (bi, b) in blocks.iter().enumerate() {
        let m = [0, 16, 32, 48].map(|o| vceqq_u8(ld(b, o), nv));
        // One cheap OR + horizontal max tells us whether ANY of the 64 bytes matched; only then pay for locating it.
        if vmaxvq_u8(vorrq_u8(vorrq_u8(m[0], m[1]), vorrq_u8(m[2], m[3]))) != 0 {
            for (j, mj) in m.iter().enumerate() {
                let mask = nibble_mask(*mj);
                if mask != 0 {
                    return Some(bi * 64 + j * 16 + (mask.trailing_zeros() / 4) as usize);
                }
            }
        }
    }
    let base = blocks.len() * 64;
    let (c16, tail) = rest.as_chunks::<16>();
    for (i, c) in c16.iter().enumerate() {
        let mask = nibble_mask(vceqq_u8(ld(c, 0), nv));
        if mask != 0 {
            return Some(base + i * 16 + (mask.trailing_zeros() / 4) as usize);
        }
    }
    super::scalar::find_byte(tail, n).map(|p| base + c16.len() * 16 + p)
}
#[target_feature(enable = "neon")]
pub fn count_byte(h: &[u8], n: u8) -> usize {
    let nv = vdupq_n_u8(n);
    let (ch, tail) = h.as_chunks::<16>();
    let mut total = 0usize;
    for blk in ch.chunks(255) {
        let mut acc = vdupq_n_u8(0);
        for c in blk {
            acc = vsubq_u8(acc, vceqq_u8(ld(c, 0), nv)); // match = 0xFF = -1, so subtracting adds 1
        }
        total += vaddlvq_u8(acc) as usize;
    }
    total + super::scalar::count_byte(tail, n)
}
#[target_feature(enable = "neon")]
pub fn ascii_prefix(a: &[u8]) -> usize {
    let (ch, tail) = a.as_chunks::<32>();
    for (i, c) in ch.iter().enumerate() {
        if vmaxvq_u8(vorrq_u8(ld(c, 0), ld(c, 16))) >= 0x80 {
            return i * 32 + super::scalar::ascii_prefix(c);
        }
    }
    ch.len() * 32 + super::scalar::ascii_prefix(tail)
}
#[target_feature(enable = "neon")]
#[allow(clippy::needless_range_loop)] // the loop index picks the same lane in several fixed-size blocks at once
pub fn popcount(a: &[u8]) -> u64 {
    let (ch, tail) = a.as_chunks::<64>();
    let mut total = 0u64;
    for blk in ch.chunks(1024) {
        let mut acc = [vdupq_n_u16(0); 4]; // per block each u16 lane gains <= 16: 1024 blocks <= 16384
        for c in blk {
            for k in 0..4 {
                acc[k] = vpadalq_u8(acc[k], vcntq_u8(ld(c, 16 * k))); // CNT: per-byte popcount in one instruction
            }
        }
        total += acc.iter().map(|&x| vaddlvq_u16(x) as u64).sum::<u64>();
    }
    total + super::scalar::popcount(tail)
}
#[target_feature(enable = "neon")]
pub fn sat_add(a: &[u8], b: &[u8], out: &mut [u8]) {
    assert!(a.len() == b.len() && a.len() == out.len());
    let (ca, ta) = a.as_chunks::<16>();
    let (cb, tb) = b.as_chunks::<16>();
    let (co, to) = out.as_chunks_mut::<16>();
    for ((x, y), o) in ca.iter().zip(cb).zip(co.iter_mut()) {
        let r = vqaddq_u8(ld(x, 0), ld(y, 0)); // UQADD: saturating unsigned add
        // SAFETY: `o` is a &mut [u8; 16]: 16 writable bytes; vst1q_u8 needs no alignment.
        unsafe { vst1q_u8(o.as_mut_ptr(), r) };
    }
    super::scalar::sat_add(ta, tb, to);
}
