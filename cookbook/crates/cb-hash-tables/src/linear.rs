//! A hash table with linear probing: the keys sit in one array and a probe walks forward one slot at a time.
//!
//! This is the baseline the Swiss table is judged against. A lookup hashes the key, goes to its slot, and compares keys until
//! it finds the key or an empty slot. It is the simplest open-addressing table, and its cost rises steeply with load: at a
//! load factor `a` a miss visits about `(1 + 1/(1-a)^2) / 2` slots, which is 2.5 at one half and 32 at seven eighths.
//!
//! `u64::MAX` marks an empty slot, so it cannot be a key. There is no removal; the Swiss table has it.

pub struct Linear {
    keys: Vec<u64>,
    vals: Vec<u64>,
    mask: usize,
    len: usize,
    hash: fn(u64) -> u64,
}

const EMPTY: u64 = u64::MAX;

impl Linear {
    /// A table of exactly `buckets` slots (a power of two). It never grows: filling it completely would loop, so `insert`
    /// refuses the last slot.
    pub fn with_buckets(buckets: usize, hash: fn(u64) -> u64) -> Linear {
        assert!(buckets.is_power_of_two());
        Linear { keys: vec![EMPTY; buckets], vals: vec![0; buckets], mask: buckets - 1, len: 0, hash }
    }

    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    pub fn buckets(&self) -> usize {
        self.keys.len()
    }

    pub fn load(&self) -> f64 {
        self.len as f64 / self.keys.len() as f64
    }

    /// Returns false if the table is full to its last slot.
    pub fn insert(&mut self, key: u64, val: u64) -> bool {
        assert!(key != EMPTY);
        let mut i = (self.hash)(key) as usize & self.mask;
        loop {
            let k = self.keys[i];
            if k == key {
                self.vals[i] = val;
                return true;
            }
            if k == EMPTY {
                if self.len + 1 == self.keys.len() {
                    return false;
                }
                self.keys[i] = key;
                self.vals[i] = val;
                self.len += 1;
                return true;
            }
            i = (i + 1) & self.mask;
        }
    }

    #[inline]
    pub fn get(&self, key: u64) -> Option<u64> {
        let mut i = (self.hash)(key) as usize & self.mask;
        loop {
            let k = self.keys[i];
            if k == key {
                return Some(self.vals[i]);
            }
            if k == EMPTY {
                return None;
            }
            i = (i + 1) & self.mask;
        }
    }

    /// Slots visited by a lookup of `key`.
    pub fn probes(&self, key: u64) -> usize {
        let mut i = (self.hash)(key) as usize & self.mask;
        let mut n = 1;
        loop {
            let k = self.keys[i];
            if k == key || k == EMPTY {
                return n;
            }
            i = (i + 1) & self.mask;
            n += 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hashers::mix64;
    use std::collections::HashMap;

    #[test]
    fn behaves_like_a_hashmap() {
        let mut t = Linear::with_buckets(1 << 12, mix64);
        let mut m = HashMap::new();
        let mut rng = perf_measure::rng::Rng(1);
        for _ in 0..3000 {
            let (k, v) = (rng.below(2000), rng.next_u64());
            assert!(t.insert(k, v));
            m.insert(k, v);
        }
        assert_eq!(t.len(), m.len());
        for k in 0..4000 {
            assert_eq!(t.get(k), m.get(&k).copied(), "key {k}");
        }
    }

    #[test]
    fn a_miss_costs_more_as_the_table_fills() {
        let probes_at = |load: f64| {
            let mut t = Linear::with_buckets(1 << 14, mix64);
            let n = (load * t.buckets() as f64) as u64;
            for k in 0..n {
                t.insert(k, k);
            }
            (1_000_000u64..1_020_000).map(|k| t.probes(k)).sum::<usize>() as f64 / 20_000.0
        };
        let (a, b) = (probes_at(0.5), probes_at(0.875));
        assert!((1.8..3.5).contains(&a), "{a}");
        assert!((15.0..60.0).contains(&b), "{b}");
    }

    #[test]
    fn refuses_to_fill_the_last_slot() {
        let mut t = Linear::with_buckets(8, mix64);
        let ok = (0..8).filter(|&k| t.insert(k, k)).count();
        assert_eq!(ok, 7);
    }
}
