//! An open-addressing hash table with 16-byte slots, load factor one half, probed by key. Slot empty = key 0 (keys are
//! non-zero). `get` is the oracle.

use crate::adaptive;
use crate::prefetch::{prefetch, prefetch_form};

#[derive(Clone, Copy)]
#[repr(C)]
pub struct Slot {
    pub key: u64,
    pub val: u32,
    _pad: u32,
}

pub struct Table {
    slots: Vec<Slot>,
    mask: usize,
}

#[inline(always)]
pub fn hash(k: u64) -> usize {
    ((k.wrapping_mul(0x9E37_79B9_7F4A_7C15)) >> 20) as usize
}

impl Table {
    pub fn with_capacity(n: usize) -> Table {
        let cap = (n * 2).next_power_of_two().max(16);
        Table { slots: vec![Slot { key: 0, val: 0, _pad: 0 }; cap], mask: cap - 1 }
    }
    pub fn insert(&mut self, key: u64, val: u32) {
        assert!(key != 0);
        let mut i = hash(key) & self.mask;
        loop {
            let s = &mut self.slots[i];
            if s.key == 0 || s.key == key {
                *s = Slot { key, val, _pad: 0 };
                return;
            }
            i = (i + 1) & self.mask;
        }
    }
    pub fn bytes(&self) -> usize {
        self.slots.len() * 16
    }

    #[inline(always)]
    pub fn get(&self, key: u64) -> Option<u32> {
        if key == 0 {
            return None;
        }
        let mut i = hash(key) & self.mask;
        loop {
            let s = &self.slots[i];
            if s.key == key {
                return Some(s.val);
            }
            if s.key == 0 {
                return None;
            }
            i = (i + 1) & self.mask;
        }
    }
    #[inline(always)]
    fn slot_ptr(&self, key: u64) -> *const Slot {
        &self.slots[hash(key) & self.mask] as *const Slot
    }
}

/// One lookup at a time. The out-of-order core overlaps some misses on its own; the loop body is short, so a few queries fit in
/// its window. This is the baseline the others must beat.
pub fn probe_plain(t: &Table, keys: &[u64], out: &mut Vec<Option<u32>>) {
    out.clear();
    out.extend(keys.iter().map(|&k| t.get(k)));
}

/// Look-ahead: before probing key `i`, prefetch the slot of key `i + d`.
pub fn probe_lookahead(t: &Table, keys: &[u64], d: usize, out: &mut Vec<Option<u32>>) {
    out.clear();
    lookahead_range(t, keys, 0..keys.len(), d, out);
}

/// The look-ahead loop over part of a batch. Kept out of line so that a fixed and a measured distance run the very same
/// machine code, and a difference between them is the distance's.
#[inline(never)]
fn lookahead_range(t: &Table, keys: &[u64], range: std::ops::Range<usize>, d: usize, out: &mut Vec<Option<u32>>) {
    for i in range {
        if let Some(&k) = keys.get(i + d) {
            prefetch(t.slot_ptr(k));
        }
        out.push(t.get(keys[i]));
    }
}

/// Group prefetching: hash and prefetch `g` keys, then probe them.
pub fn probe_group(t: &Table, keys: &[u64], g: usize, out: &mut Vec<Option<u32>>) {
    out.clear();
    for chunk in keys.chunks(g.max(1)) {
        for &k in chunk {
            prefetch(t.slot_ptr(k));
        }
        for &k in chunk {
            out.push(t.get(k));
        }
    }
}

/// Look-ahead with one of the `prfm` forms of `prefetch`, to price the addressing form.
pub fn probe_lookahead_form<const F: u8>(t: &Table, keys: &[u64], d: usize, out: &mut Vec<Option<u32>>) {
    out.clear();
    for i in 0..keys.len() {
        if let Some(&k) = keys.get(i + d) {
            prefetch_form::<F, Slot>(t.slots.as_ptr(), hash(k) & t.mask);
        }
        out.push(t.get(keys[i]));
    }
}

/// The distance measured while running, as ClickHouse's `PrefetchingHelper` does: probe the first `SAMPLE` keys with the
/// smallest distance, time them, choose the distance from that cost and probe the rest with it. Returns the distance.
pub fn probe_adaptive(t: &Table, keys: &[u64], out: &mut Vec<Option<u32>>) -> usize {
    out.clear();
    let sample = adaptive::SAMPLE.min(keys.len());
    let start = std::time::Instant::now();
    lookahead_range(t, keys, 0..sample, adaptive::MIN, out);
    let ns = start.elapsed().as_nanos() as f64 / sample.max(1) as f64;
    let d = adaptive::distance(ns, adaptive::MIN, adaptive::MAX);
    lookahead_range(t, keys, sample..keys.len(), d, out);
    d
}
