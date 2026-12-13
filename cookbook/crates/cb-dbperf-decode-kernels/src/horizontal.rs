//! Parquet-style packing: values are stored back to back, `w` bits each, least significant bits first.

use crate::mask;

pub fn pack(values: &[u32], w: u32) -> Vec<u32> {
    let mut out = vec![0u32; (values.len() * w as usize + 31) / 32 + 1];
    for (i, &v) in values.iter().enumerate() {
        debug_assert!(w == 32 || v <= mask(w));
        let bit = i * w as usize;
        let (word, off) = (bit / 32, (bit % 32) as u32);
        out[word] |= v << off;
        if off + w > 32 {
            out[word + 1] |= v >> (32 - off);
        }
    }
    out
}

/// Generic loop: position arithmetic and a branch for every value.
pub fn unpack_naive(packed: &[u32], n: usize, w: u32, out: &mut Vec<u32>) {
    out.clear();
    for i in 0..n {
        let bit = i * w as usize;
        let (word, off) = (bit / 32, (bit % 32) as u32);
        let mut v = packed[word] >> off;
        if off + w > 32 {
            v |= packed[word + 1] << (32 - off);
        }
        out.push(v & mask(w));
    }
}

/// One block of 32 values for a width known at compile time: every shift is a constant.
#[inline(always)]
fn block<const W: u32>(packed: &[u32], out: &mut [u32]) {
    for i in 0..32usize {
        let bit = i * W as usize;
        let (word, off) = (bit / 32, (bit % 32) as u32);
        let mut v = packed[word] >> off;
        if off + W > 32 {
            v |= packed[word + 1] << (32 - off);
        }
        out[i] = v & mask(W);
    }
}

fn unpack_blocks<const W: u32>(packed: &[u32], n: usize, out: &mut Vec<u32>) {
    out.clear();
    out.resize(n, 0);
    let full = n / 32;
    for b in 0..full {
        block::<W>(&packed[b * W as usize..], &mut out[b * 32..b * 32 + 32]);
    }
    // The tail (under 32 values) goes through the generic path.
    let mut tail = Vec::new();
    if full * 32 < n {
        let start_bit = full * 32 * W as usize;
        debug_assert_eq!(start_bit % 32, 0);
        unpack_naive(&packed[start_bit / 32..], n - full * 32, W, &mut tail);
        out[full * 32..].copy_from_slice(&tail);
    }
}

macro_rules! dispatch {
    ($w:expr, $f:ident, $($arg:expr),*) => {
        match $w {
            1 => $f::<1>($($arg),*), 2 => $f::<2>($($arg),*), 3 => $f::<3>($($arg),*), 4 => $f::<4>($($arg),*),
            5 => $f::<5>($($arg),*), 6 => $f::<6>($($arg),*), 7 => $f::<7>($($arg),*), 8 => $f::<8>($($arg),*),
            9 => $f::<9>($($arg),*), 10 => $f::<10>($($arg),*), 11 => $f::<11>($($arg),*), 12 => $f::<12>($($arg),*),
            13 => $f::<13>($($arg),*), 14 => $f::<14>($($arg),*), 15 => $f::<15>($($arg),*), 16 => $f::<16>($($arg),*),
            17 => $f::<17>($($arg),*), 18 => $f::<18>($($arg),*), 19 => $f::<19>($($arg),*), 20 => $f::<20>($($arg),*),
            21 => $f::<21>($($arg),*), 22 => $f::<22>($($arg),*), 23 => $f::<23>($($arg),*), 24 => $f::<24>($($arg),*),
            25 => $f::<25>($($arg),*), 26 => $f::<26>($($arg),*), 27 => $f::<27>($($arg),*), 28 => $f::<28>($($arg),*),
            29 => $f::<29>($($arg),*), 30 => $f::<30>($($arg),*), 31 => $f::<31>($($arg),*), 32 => $f::<32>($($arg),*),
            _ => panic!("width must be 1..=32"),
        }
    };
}
pub(crate) use dispatch;

/// Unrolled per width.
pub fn unpack_unrolled(packed: &[u32], n: usize, w: u32, out: &mut Vec<u32>) {
    dispatch!(w, unpack_blocks, packed, n, out)
}
