//! Radix-partitioned join: split build and probe by the top `bits` of the hash, then join partition by partition with a table
//! small enough to stay in cache. Partitioning is a scatter: one output stream per partition. `partition_plain` pushes to a
//! `Vec` per partition; `partition_wc` stages 8 entries (a 128-byte run) per partition in a small buffer first, so the
//! writes to each partition happen a few cache lines at a time.

use crate::hash;
use crate::join::{probe, Flat, JoinTable};

pub type Part = Vec<Vec<(u64, u32)>>;

#[inline(always)]
fn part_of(k: u64, bits: u32) -> usize {
    (hash(k) >> (64 - bits)) as usize
}

pub fn partition_plain(keys: &[u64], vals: &[u32], bits: u32) -> Part {
    let mut parts: Part = (0..1usize << bits).map(|_| Vec::new()).collect();
    for (&k, &v) in keys.iter().zip(vals) {
        parts[part_of(k, bits)].push((k, v));
    }
    parts
}

const WC: usize = 8;

pub fn partition_wc(keys: &[u64], vals: &[u32], bits: u32) -> Part {
    let p = 1usize << bits;
    let mut parts: Part = (0..p).map(|_| Vec::new()).collect();
    let mut buf: Vec<[(u64, u32); WC]> = vec![[(0, 0); WC]; p];
    let mut fill = vec![0u8; p];
    for (&k, &v) in keys.iter().zip(vals) {
        let i = part_of(k, bits);
        let f = fill[i] as usize;
        buf[i][f] = (k, v);
        if f + 1 == WC {
            parts[i].extend_from_slice(&buf[i]);
            fill[i] = 0;
        } else {
            fill[i] = (f + 1) as u8;
        }
    }
    for i in 0..p {
        parts[i].extend_from_slice(&buf[i][..fill[i] as usize]);
    }
    parts
}

/// Join with the given partitioner. `bits` = 0 means no partitioning (one big table).
pub fn join(bk: &[u64], bv: &[u32], pk: &[u64], pp: &[u32], bits: u32, wc: bool) -> (u64, u64) {
    if bits == 0 {
        return probe(&Flat::build(bk, bv), pk, pp);
    }
    let part = |k: &[u64], v: &[u32]| if wc { partition_wc(k, v, bits) } else { partition_plain(k, v, bits) };
    let (b, p) = (part(bk, bv), part(pk, pp));
    let (mut m, mut s) = (0u64, 0u64);
    for (bp, pp_) in b.iter().zip(&p) {
        if bp.is_empty() {
            continue;
        }
        let (k, v): (Vec<u64>, Vec<u32>) = bp.iter().cloned().unzip();
        let t = Flat::build_salted(&k, &v, 0x5851_F42D_4C95_7F2D);
        for &(key, pay) in pp_ {
            if let Some(val) = t.get(key) {
                m += 1;
                s = s.wrapping_add(val as u64 * pay as u64);
            }
        }
    }
    (m, s)
}
