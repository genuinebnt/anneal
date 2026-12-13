//! An open-addressing hash table with 16-byte slots, load factor one half, probed by key. Slot empty = key 0 (keys are
//! non-zero). `get` is the oracle.

use crate::prefetch::prefetch;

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
    for i in 0..keys.len() {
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
