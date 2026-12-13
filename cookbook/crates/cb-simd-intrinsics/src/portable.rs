//! The portable variant: plain Rust shaped so LLVM auto-vectorises it.
//!
//! Fixed-size lane arrays and branch-free inner loops over `[T; N]` blocks: LLVM turns `for k in 0..N { acc[k] += c[k] }`
//! into one vector op. Early-exit loops are NOT vectorised, so `find` ORs a whole block first and only then locates the byte.
pub fn sum_u8(a: &[u8]) -> u64 {
    let (ch, tail) = a.as_chunks::<16>();
    let mut acc = [0u64; 16];
    for c in ch {
        for k in 0..16 {
            acc[k] += c[k] as u64;
        }
    }
    acc.iter().sum::<u64>() + super::scalar::sum_u8(tail)
}
pub fn sum_u32(a: &[u32]) -> u64 {
    let (ch, tail) = a.as_chunks::<8>();
    let mut acc = [0u64; 8];
    for c in ch {
        for k in 0..8 {
            acc[k] += c[k] as u64;
        }
    }
    acc.iter().sum::<u64>() + super::scalar::sum_u32(tail)
}
pub fn sum_f32(a: &[f32]) -> f32 {
    let (ch, tail) = a.as_chunks::<16>();
    let mut acc = [0f32; 16];
    for c in ch {
        for k in 0..16 {
            acc[k] += c[k];
        }
    }
    acc.iter().sum::<f32>() + super::scalar::sum_f32(tail)
}
pub fn dot_f32(a: &[f32], b: &[f32]) -> f32 {
    assert_eq!(a.len(), b.len());
    let (ca, ta) = a.as_chunks::<16>();
    let (cb, tb) = b.as_chunks::<16>();
    let mut acc = [0f32; 16];
    for (x, y) in ca.iter().zip(cb) {
        for k in 0..16 {
            acc[k] += x[k] * y[k];
        }
    }
    acc.iter().sum::<f32>() + super::scalar::dot_f32(ta, tb)
}
pub fn max_u8(a: &[u8]) -> u8 {
    let (ch, tail) = a.as_chunks::<16>();
    let mut acc = [0u8; 16];
    for c in ch {
        for k in 0..16 {
            acc[k] = acc[k].max(c[k]);
        }
    }
    acc.iter()
        .copied()
        .max()
        .unwrap()
        .max(super::scalar::max_u8(tail))
}
#[allow(clippy::needless_range_loop)] // `for k in 0..N` over fixed-size lane arrays is the shape LLVM vectorises
pub fn find_byte(h: &[u8], n: u8) -> Option<usize> {
    let (ch, tail) = h.as_chunks::<32>();
    for (i, c) in ch.iter().enumerate() {
        let mut any = 0u8;
        for k in 0..32 {
            any |= (c[k] == n) as u8;
        }
        if any != 0 {
            return Some(i * 32 + c.iter().position(|&b| b == n).unwrap());
        }
    }
    super::scalar::find_byte(tail, n).map(|p| ch.len() * 32 + p)
}
pub fn count_byte(h: &[u8], n: u8) -> usize {
    let (ch, tail) = h.as_chunks::<16>();
    let mut total = 0usize;
    for blk in ch.chunks(255) {
        let mut acc = [0u8; 16]; // each lane gains <= 1 per block: 255 blocks cannot overflow u8
        for c in blk {
            for k in 0..16 {
                acc[k] += (c[k] == n) as u8;
            }
        }
        total += acc.iter().map(|&x| x as usize).sum::<usize>();
    }
    total + super::scalar::count_byte(tail, n)
}
#[allow(clippy::needless_range_loop)] // `for k in 0..N` over fixed-size lane arrays is the shape LLVM vectorises
pub fn ascii_prefix(a: &[u8]) -> usize {
    let (ch, tail) = a.as_chunks::<32>();
    for (i, c) in ch.iter().enumerate() {
        let mut or = 0u8;
        for k in 0..32 {
            or |= c[k];
        }
        if or >= 0x80 {
            return i * 32 + super::scalar::ascii_prefix(c);
        }
    }
    ch.len() * 32 + super::scalar::ascii_prefix(tail)
}
pub fn popcount(a: &[u8]) -> u64 {
    let (ch, tail) = a.as_chunks::<8>();
    ch.iter()
        .map(|c| u64::from_le_bytes(*c).count_ones() as u64)
        .sum::<u64>()
        + super::scalar::popcount(tail)
}
pub fn sat_add(a: &[u8], b: &[u8], out: &mut [u8]) {
    assert!(a.len() == b.len() && a.len() == out.len());
    for ((o, &x), &y) in out.iter_mut().zip(a).zip(b) {
        *o = x.saturating_add(y);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn count_byte_flushes_its_u8_lanes_before_they_overflow() {
        // 255 blocks of 16 bytes fill each u8 lane to 255; one more block would overflow without the flush.
        let all = vec![7u8; 16 * 300 + 5];
        assert_eq!(count_byte(&all, 7), all.len());
    }

    #[test]
    fn find_byte_finds_a_match_in_the_tail_after_the_blocks() {
        let mut h = vec![0u8; 70]; // two 32-byte blocks and a 6-byte tail
        h[67] = 9;
        assert_eq!(find_byte(&h, 9), Some(67));
    }
}
