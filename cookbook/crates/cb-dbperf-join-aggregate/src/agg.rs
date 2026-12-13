//! Group-by SUM over `(key, value)` rows. All return `(key, sum)` sorted by key.

use crate::hash;
use std::collections::HashMap;

pub fn oracle(keys: &[u64], vals: &[u32]) -> Vec<(u64, u64)> {
    let mut m: std::collections::BTreeMap<u64, u64> = Default::default();
    for (&k, &v) in keys.iter().zip(vals) {
        *m.entry(k).or_default() += v as u64;
    }
    m.into_iter().collect()
}

/// `std::HashMap` with the default SipHash.
pub fn std_map(keys: &[u64], vals: &[u32]) -> Vec<(u64, u64)> {
    let mut m: HashMap<u64, u64> = HashMap::new();
    for (&k, &v) in keys.iter().zip(vals) {
        *m.entry(k).or_default() += v as u64;
    }
    let mut r: Vec<_> = m.into_iter().collect();
    r.sort();
    r
}

/// Open addressing, key 0 = empty (keys non-zero), grown by doubling at load one half.
pub struct FlatAgg {
    slots: Vec<(u64, u64)>,
    len: usize,
    shift: u32,
}

impl FlatAgg {
    pub fn new(cap_hint: usize) -> FlatAgg {
        let bits = (cap_hint.max(8) * 2).next_power_of_two().trailing_zeros();
        FlatAgg { slots: vec![(0, 0); 1 << bits], len: 0, shift: 64 - bits }
    }
    #[inline(always)]
    pub fn add(&mut self, key: u64, v: u64) {
        if self.len * 2 >= self.slots.len() {
            self.grow();
        }
        let mask = self.slots.len() - 1;
        let mut i = (hash(key) >> self.shift) as usize;
        loop {
            let s = &mut self.slots[i];
            if s.0 == key {
                s.1 += v;
                return;
            }
            if s.0 == 0 {
                *s = (key, v);
                self.len += 1;
                return;
            }
            i = (i + 1) & mask;
        }
    }
    fn grow(&mut self) {
        let old = std::mem::take(&mut self.slots);
        self.shift -= 1;
        self.slots = vec![(0, 0); old.len() * 2];
        self.len = 0;
        for (k, v) in old {
            if k != 0 {
                self.add(k, v);
            }
        }
    }
    pub fn into_sorted(self) -> Vec<(u64, u64)> {
        let mut r: Vec<_> = self.slots.into_iter().filter(|s| s.0 != 0).collect();
        r.sort();
        r
    }
}

pub fn flat(keys: &[u64], vals: &[u32]) -> Vec<(u64, u64)> {
    let mut t = FlatAgg::new(1024);
    for (&k, &v) in keys.iter().zip(vals) {
        t.add(k, v as u64);
    }
    t.into_sorted()
}

/// A direct-mapped cache of `slots` entries in front of the big table: a row adds into its cache slot; if the slot holds a
/// different key, that key's partial sum is flushed to the big table first. Hot keys then rarely reach the big table.
pub fn preagg(keys: &[u64], vals: &[u32], slots: usize) -> Vec<(u64, u64)> {
    let slots = slots.next_power_of_two();
    let mask = slots - 1;
    let mut cache: Vec<(u64, u64)> = vec![(0, 0); slots];
    let mut big = FlatAgg::new(1024);
    for (&k, &v) in keys.iter().zip(vals) {
        let c = &mut cache[(hash(k) as usize >> 3) & mask];
        if c.0 == k {
            c.1 += v as u64;
        } else {
            if c.0 != 0 {
                big.add(c.0, c.1);
            }
            *c = (k, v as u64);
        }
    }
    for &(k, s) in &cache {
        if k != 0 {
            big.add(k, s);
        }
    }
    big.into_sorted()
}
