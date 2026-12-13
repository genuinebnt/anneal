//! Three join tables. Build keys are distinct and non-zero. A probe returns the matching build value.

use crate::hash;

pub trait JoinTable {
    fn build(keys: &[u64], vals: &[u32]) -> Self;
    fn get(&self, key: u64) -> Option<u32>;
    fn bytes(&self) -> usize;
}

/// Directory of heads plus an entry array with `next` links.
pub struct Chained {
    dir: Vec<u32>, // 0 = empty, else entry index + 1
    entries: Vec<(u64, u32, u32)>, // key, value, next
    shift: u32,
}

impl JoinTable for Chained {
    fn build(keys: &[u64], vals: &[u32]) -> Chained {
        let bits = (keys.len().max(2) * 2).next_power_of_two().trailing_zeros();
        let mut t = Chained { dir: vec![0; 1 << bits], entries: Vec::with_capacity(keys.len()), shift: 64 - bits };
        for (&k, &v) in keys.iter().zip(vals) {
            let slot = (hash(k) >> t.shift) as usize;
            t.entries.push((k, v, t.dir[slot]));
            t.dir[slot] = t.entries.len() as u32;
        }
        t
    }
    #[inline(always)]
    fn get(&self, key: u64) -> Option<u32> {
        let mut e = self.dir[(hash(key) >> self.shift) as usize];
        while e != 0 {
            let en = &self.entries[e as usize - 1];
            if en.0 == key {
                return Some(en.1);
            }
            e = en.2;
        }
        None
    }
    fn bytes(&self) -> usize {
        self.dir.len() * 4 + self.entries.len() * 24
    }
}

/// Open addressing, one array, linear probing at load at most one half. Key 0 marks an empty slot.
pub struct Flat {
    slots: Vec<(u64, u32)>,
    shift: u32,
    mask: usize,
    /// XORed into the key before hashing. A radix join partitions by the top bits of `hash(key)`, so every key in one
    /// partition shares them; a table that used the same bits would put the whole partition in a few slots. A salt
    /// gives the table independent bits.
    salt: u64,
}

impl Flat {
    /// The longest run of occupied slots: a probe that starts inside it may walk the whole run.
    pub fn longest_run(&self) -> usize {
        let (mut best, mut cur) = (0, 0);
        for s in &self.slots {
            cur = if s.0 != 0 { cur + 1 } else { 0 };
            best = best.max(cur);
        }
        best
    }

    pub fn build_salted(keys: &[u64], vals: &[u32], salt: u64) -> Flat {
        let bits = (keys.len().max(2) * 2).next_power_of_two().trailing_zeros();
        let mut t = Flat { slots: vec![(0, 0); 1 << bits], shift: 64 - bits, mask: (1 << bits) - 1, salt };
        for (&k, &v) in keys.iter().zip(vals) {
            let mut i = (hash(k ^ t.salt) >> t.shift) as usize;
            while t.slots[i].0 != 0 {
                i = (i + 1) & t.mask;
            }
            t.slots[i] = (k, v);
        }
        t
    }
}

impl JoinTable for Flat {
    fn build(keys: &[u64], vals: &[u32]) -> Flat {
        Flat::build_salted(keys, vals, 0)
    }
    #[inline(always)]
    fn get(&self, key: u64) -> Option<u32> {
        let mut i = (hash(key ^ self.salt) >> self.shift) as usize;
        loop {
            let (k, v) = self.slots[i];
            if k == key {
                return Some(v);
            }
            if k == 0 {
                return None;
            }
            i = (i + 1) & self.mask;
        }
    }
    fn bytes(&self) -> usize {
        self.slots.len() * 16
    }
}

/// Chained, with a 16-bit Bloom tag in the top of every directory entry: `[tag:16][index+1:48]`. The tag of a key sets one of
/// 16 bits chosen by hash bits that the directory index does not use. A probe whose bit is absent from the entry's tag cannot
/// match anything in the chain, so the entries are not read.
pub struct Tagged {
    dir: Vec<u64>,
    entries: Vec<(u64, u32, u32)>,
    shift: u32,
}

#[inline(always)]
fn tag_bit(h: u64) -> u64 {
    1u64 << (48 + ((h >> 20) & 15))
}

impl JoinTable for Tagged {
    fn build(keys: &[u64], vals: &[u32]) -> Tagged {
        let bits = (keys.len().max(2) * 2).next_power_of_two().trailing_zeros();
        let mut t = Tagged { dir: vec![0; 1 << bits], entries: Vec::with_capacity(keys.len()), shift: 64 - bits };
        for (&k, &v) in keys.iter().zip(vals) {
            let h = hash(k);
            let slot = (h >> t.shift) as usize;
            let old = t.dir[slot];
            t.entries.push((k, v, (old & 0xFFFF_FFFF_FFFF) as u32));
            let idx = t.entries.len() as u64;
            t.dir[slot] = ((old >> 48) << 48 | tag_bit(h)) & !0xFFFF_FFFF_FFFF | idx;
        }
        t
    }
    #[inline(always)]
    fn get(&self, key: u64) -> Option<u32> {
        let h = hash(key);
        let d = self.dir[(h >> self.shift) as usize];
        if d & tag_bit(h) == 0 {
            return None; // the Bloom tag rules the key out without reading an entry
        }
        let mut e = d & 0xFFFF_FFFF_FFFF;
        while e != 0 {
            let en = &self.entries[e as usize - 1];
            if en.0 == key {
                return Some(en.1);
            }
            e = en.2 as u64;
        }
        None
    }
    fn bytes(&self) -> usize {
        self.dir.len() * 8 + self.entries.len() * 24
    }
}

/// Probe `keys`, return (matches, sum of build value * probe payload).
pub fn probe<T: JoinTable>(t: &T, keys: &[u64], payload: &[u32]) -> (u64, u64) {
    let (mut m, mut s) = (0u64, 0u64);
    for (&k, &p) in keys.iter().zip(payload) {
        if let Some(v) = t.get(k) {
            m += 1;
            s = s.wrapping_add(v as u64 * p as u64);
        }
    }
    (m, s)
}

/// Oracle with `std::HashMap`.
pub fn oracle(bk: &[u64], bv: &[u32], pk: &[u64], pp: &[u32]) -> (u64, u64) {
    let map: std::collections::HashMap<u64, u32> = bk.iter().cloned().zip(bv.iter().cloned()).collect();
    let (mut m, mut s) = (0u64, 0u64);
    for (&k, &p) in pk.iter().zip(pp) {
        if let Some(&v) = map.get(&k) {
            m += 1;
            s = s.wrapping_add(v as u64 * p as u64);
        }
    }
    (m, s)
}
