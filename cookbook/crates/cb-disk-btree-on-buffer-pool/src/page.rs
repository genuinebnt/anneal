//! The page layout. Every page is `PAGE_SIZE` bytes, little endian:
//!
//! ```text
//!  0  kind   u8     0 free, 1 leaf, 2 internal, 3 meta
//!  2  n      u16    entries in use
//!  8  lsn    u64    LSN of the last log record that changed this page (the redo test)
//! 16  aux    u64    leaf: next leaf id (0 = none); internal: child 0; meta: root id (0 = empty tree)
//! 24  entries, 16 bytes each:  leaf (key, value);  internal (separator key i, child i+1)
//! ```
//!
//! An internal page with `n` keys has `n + 1` children: child 0 is `aux`, child `i + 1` is entry `i`'s second word. Keys
//! below separator 0 go to child 0; keys in `[sep_i, sep_(i+1))` go to child `i + 1`. Page 0 is always the meta page, so a
//! child or next pointer of 0 can mean "none". Fixed 8-byte keys and values keep the arithmetic readable; a slotted page
//! with variable keys (see `cb-slotted-pages`-style recipes) changes the search and the split point, not the algorithm.

use crate::storage::{PAGE_SIZE, PageBuf};

pub const FREE: u8 = 0;
pub const LEAF: u8 = 1;
pub const INTERNAL: u8 = 2;
pub const META: u8 = 3;
pub const HEADER: usize = 24;
pub const ENTRY: usize = 16;
/// Most entries one page can hold with this layout.
pub const FIT: usize = (PAGE_SIZE - HEADER) / ENTRY;

fn rd(p: &PageBuf, at: usize) -> u64 {
    u64::from_le_bytes(p[at..at + 8].try_into().unwrap())
}
fn wr(p: &mut PageBuf, at: usize, v: u64) {
    p[at..at + 8].copy_from_slice(&v.to_le_bytes());
}

/// Header bytes 4..8 hold a CRC-32 of the whole page taken with those four bytes zero. A page is sealed when it is written to
/// storage (not in memory, where the log stamps the LSN), and checked when it is read back. An all-zero page is a page that
/// was allocated and never written, and counts as valid.
pub fn seal(p: &mut PageBuf) {
    p[4..8].fill(0);
    let c = crate::wal::crc32(p);
    p[4..8].copy_from_slice(&c.to_le_bytes());
}

pub fn page_ok(p: &PageBuf) -> bool {
    if p.iter().all(|&b| b == 0) {
        return true;
    }
    let stored = u32::from_le_bytes([p[4], p[5], p[6], p[7]]);
    let mut q = *p;
    q[4..8].fill(0);
    crate::wal::crc32(&q) == stored
}

pub fn kind(p: &PageBuf) -> u8 {
    p[0]
}
pub fn n(p: &PageBuf) -> usize {
    u16::from_le_bytes([p[2], p[3]]) as usize
}
pub fn lsn(p: &PageBuf) -> u64 {
    rd(p, 8)
}
pub fn set_lsn(p: &mut PageBuf, v: u64) {
    wr(p, 8, v)
}
pub fn aux(p: &PageBuf) -> u64 {
    rd(p, 16)
}
pub fn set_aux(p: &mut PageBuf, v: u64) {
    wr(p, 16, v)
}
pub fn key_at(p: &PageBuf, i: usize) -> u64 {
    rd(p, HEADER + i * ENTRY)
}
pub fn word_at(p: &PageBuf, i: usize) -> u64 {
    rd(p, HEADER + i * ENTRY + 8)
}

/// First index whose key is >= `key` (binary search on the page bytes; no decoding).
pub fn lower_bound(p: &PageBuf, key: u64) -> usize {
    let (mut lo, mut hi) = (0, n(p));
    while lo < hi {
        let mid = (lo + hi) / 2;
        if key_at(p, mid) < key { lo = mid + 1 } else { hi = mid }
    }
    lo
}

/// Which child of an internal page covers `key`: the number of separators <= key picks the child.
pub fn child_for(p: &PageBuf, key: u64) -> u64 {
    let (mut lo, mut hi) = (0, n(p));
    while lo < hi {
        let mid = (lo + hi) / 2;
        if key_at(p, mid) <= key { lo = mid + 1 } else { hi = mid }
    }
    if lo == 0 { aux(p) } else { word_at(p, lo - 1) }
}

/// A page decoded into vectors. Structure changes (split, merge, borrow) are easier on this than on bytes.
#[derive(Clone, Debug, PartialEq)]
pub struct Node {
    pub leaf: bool,
    pub keys: Vec<u64>,
    /// Leaf: one value per key. Internal: `keys.len() + 1` children.
    pub vals: Vec<u64>,
    /// Leaf: next leaf id. Internal: unused.
    pub next: u64,
}

pub fn decode(p: &PageBuf) -> Node {
    let n = n(p);
    let leaf = kind(p) == LEAF;
    assert!(leaf || kind(p) == INTERNAL, "decode of a page that is not a tree node (kind {})", kind(p));
    let keys = (0..n).map(|i| key_at(p, i)).collect();
    let mut vals: Vec<u64> = Vec::with_capacity(n + 1);
    if !leaf {
        vals.push(aux(p));
    }
    vals.extend((0..n).map(|i| word_at(p, i)));
    Node { leaf, keys, vals, next: if leaf { aux(p) } else { 0 } }
}

/// Write `node` into `p`, keeping the page's LSN (the log stamps it at commit).
pub fn encode(node: &Node, p: &mut PageBuf) {
    assert!(node.keys.len() <= FIT, "node does not fit a page");
    let l = lsn(p);
    p.fill(0);
    set_lsn(p, l);
    p[0] = if node.leaf { LEAF } else { INTERNAL };
    p[2..4].copy_from_slice(&(node.keys.len() as u16).to_le_bytes());
    let first = if node.leaf { 0 } else { 1 };
    set_aux(p, if node.leaf { node.next } else { node.vals[0] });
    for (i, k) in node.keys.iter().enumerate() {
        wr(p, HEADER + i * ENTRY, *k);
        wr(p, HEADER + i * ENTRY + 8, node.vals[i + first]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn leaf_and_internal_round_trip() {
        let leaf = Node { leaf: true, keys: vec![1, 5, 9], vals: vec![10, 50, 90], next: 7 };
        let mut p = [0; PAGE_SIZE];
        encode(&leaf, &mut p);
        assert_eq!(decode(&p), leaf);
        assert_eq!((kind(&p), n(&p), aux(&p)), (LEAF, 3, 7));
        let inner = Node { leaf: false, keys: vec![10, 20], vals: vec![3, 4, 5], next: 0 };
        encode(&inner, &mut p);
        assert_eq!(decode(&p), inner);
        assert_eq!((child_for(&p, 9), child_for(&p, 10), child_for(&p, 19), child_for(&p, 20), child_for(&p, u64::MAX)), (3, 4, 4, 5, 5));
    }

    #[test]
    fn encode_keeps_the_lsn() {
        let mut p = [0; PAGE_SIZE];
        set_lsn(&mut p, 42);
        encode(&Node { leaf: true, keys: vec![], vals: vec![], next: 0 }, &mut p);
        assert_eq!(lsn(&p), 42);
    }

    #[test]
    fn lower_bound_matches_partition_point() {
        let keys: Vec<u64> = (0..FIT as u64).map(|i| i * 3).collect();
        let mut p = [0; PAGE_SIZE];
        encode(&Node { leaf: true, keys: keys.clone(), vals: keys.clone(), next: 0 }, &mut p);
        for probe in 0..(FIT as u64 * 3 + 2) {
            assert_eq!(lower_bound(&p, probe), keys.partition_point(|&k| k < probe));
        }
    }
}
