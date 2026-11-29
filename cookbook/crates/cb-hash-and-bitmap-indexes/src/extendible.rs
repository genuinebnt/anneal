//! Extendible hashing (Fagin et al.): a directory of 2^g pointers indexed by the low g bits of the hash. A full bucket
//! splits; when its local depth equals the global depth the directory doubles first. Deletes merge a bucket with its
//! buddy and halve the directory when they can.

use std::collections::HashMap;

use crate::{DynHash, Item, mix};

struct ExtBucket {
    ld: u32,
    items: Vec<Item>,
}
pub struct Extendible {
    pub(crate) cap: usize,
    pub(crate) gd: u32,
    pub(crate) dir: Vec<usize>, // 2^gd bucket ids
    buckets: Vec<ExtBucket>,
    free: Vec<usize>,
    pub(crate) len: usize,
    pub(crate) splits: u64,
    pub(crate) doublings: u64,
    pub(crate) merges: u64,
}
impl Extendible {
    pub fn new(cap: usize) -> Self {
        Extendible {
            cap,
            gd: 0,
            dir: vec![0],
            buckets: vec![ExtBucket {
                ld: 0,
                items: vec![],
            }],
            free: vec![],
            len: 0,
            splits: 0,
            doublings: 0,
            merges: 0,
        }
    }
    fn slot(&self, h: u64) -> usize {
        (h & ((1u64 << self.gd) - 1)) as usize
    }
    pub(crate) fn live_buckets(&self) -> usize {
        self.buckets.len() - self.free.len()
    }
    fn split(&mut self, bi: usize) {
        if self.buckets[bi].ld == self.gd {
            let copy = self.dir.clone();
            self.dir.extend(copy); // doubling: the new half mirrors the old, so every lookup still works
            self.gd += 1;
            self.doublings += 1;
        }
        let ld = self.buckets[bi].ld;
        let nb = match self.free.pop() {
            Some(id) => id,
            None => {
                self.buckets.push(ExtBucket {
                    ld: 0,
                    items: vec![],
                });
                self.buckets.len() - 1
            }
        };
        self.buckets[nb].ld = ld + 1;
        self.buckets[bi].ld = ld + 1;
        for it in std::mem::take(&mut self.buckets[bi].items) {
            let target = if mix(it.0) >> ld & 1 == 1 { nb } else { bi };
            self.buckets[target].items.push(it);
        }
        // Slots that agree with the old bucket on `ld` bits and have bit `ld` set now belong to the new bucket.
        for i in 0..self.dir.len() {
            if self.dir[i] == bi && (i >> ld) & 1 == 1 {
                self.dir[i] = nb;
            }
        }
        self.splits += 1;
    }
    /// Merge with the buddy while both fit one page, then halve the directory if it became redundant.
    fn try_merge(&mut self, h: u64) {
        loop {
            let s = self.slot(h);
            let bi = self.dir[s];
            let ld = self.buckets[bi].ld;
            if ld == 0 {
                break;
            }
            let buddy = self.dir[s ^ (1 << (ld - 1))];
            if buddy == bi
                || self.buckets[buddy].ld != ld
                || self.buckets[bi].items.len() + self.buckets[buddy].items.len() > self.cap
            {
                break;
            }
            let moved = std::mem::take(&mut self.buckets[buddy].items);
            self.buckets[bi].items.extend(moved);
            self.buckets[bi].ld -= 1;
            self.dir
                .iter_mut()
                .filter(|b| **b == buddy)
                .for_each(|b| *b = bi);
            self.free.push(buddy);
            self.merges += 1;
        }
        while self.gd > 0 {
            let half = self.dir.len() / 2;
            if (0..half).all(|i| self.dir[i] == self.dir[i + half]) {
                self.dir.truncate(half);
                self.gd -= 1;
            } else {
                break;
            }
        }
    }
}
impl DynHash for Extendible {
    fn get(&self, k: u64) -> Option<u64> {
        let b = &self.buckets[self.dir[self.slot(mix(k))]];
        b.items.iter().find(|it| it.0 == k).map(|it| it.1)
    }
    fn insert(&mut self, k: u64, v: u64) -> Option<u64> {
        let h = mix(k);
        let bi = self.dir[self.slot(h)];
        if let Some(it) = self.buckets[bi].items.iter_mut().find(|it| it.0 == k) {
            return Some(std::mem::replace(&mut it.1, v));
        }
        loop {
            let bi = self.dir[self.slot(h)];
            if self.buckets[bi].items.len() < self.cap {
                self.buckets[bi].items.push((k, v));
                self.len += 1;
                return None;
            }
            self.split(bi); // may need several rounds if all entries share the next bit
        }
    }
    fn remove(&mut self, k: u64) -> Option<u64> {
        let h = mix(k);
        let bi = self.dir[self.slot(h)];
        let pos = self.buckets[bi].items.iter().position(|it| it.0 == k)?;
        let (_, v) = self.buckets[bi].items.swap_remove(pos);
        self.len -= 1;
        self.try_merge(h);
        Some(v)
    }
    fn len(&self) -> usize {
        self.len
    }
    fn check(&self) {
        assert_eq!(self.dir.len(), 1 << self.gd);
        let mut refs: HashMap<usize, usize> = HashMap::new();
        for (i, &b) in self.dir.iter().enumerate() {
            *refs.entry(b).or_default() += 1;
            let bk = &self.buckets[b];
            assert!(bk.ld <= self.gd);
            // Every entry hashes to a slot that agrees with this directory position on the bucket's low `ld` bits.
            let mask = (1u64 << bk.ld) - 1;
            assert!(
                bk.items
                    .iter()
                    .all(|it| mix(it.0) & mask == i as u64 & mask),
                "entry in the wrong bucket"
            );
            assert!(bk.items.len() <= self.cap);
        }
        for (&b, &n) in &refs {
            assert_eq!(
                n,
                1 << (self.gd - self.buckets[b].ld),
                "bucket shared by 2^(g-l) slots"
            );
        }
        assert_eq!(self.live_buckets(), refs.len());
        assert_eq!(
            self.len,
            refs.keys()
                .map(|&b| self.buckets[b].items.len())
                .sum::<usize>()
        );
    }
    fn items(&self) -> Vec<Item> {
        let mut seen: Vec<usize> = self.dir.clone();
        seen.sort_unstable();
        seen.dedup();
        seen.iter()
            .flat_map(|&b| self.buckets[b].items.iter().copied())
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_full_bucket_at_global_depth_doubles_the_directory() {
        let mut h = Extendible::new(2);
        for k in 0..3 {
            h.insert(k, k);
        }
        assert!(
            h.gd >= 1 && h.doublings >= 1,
            "three keys do not fit one page of two"
        );
        assert_eq!(h.dir.len(), 1 << h.gd);
        h.check();
    }

    #[test]
    fn deletes_merge_buddies_and_halve_the_directory() {
        let mut h = Extendible::new(4);
        for k in 0..200 {
            h.insert(k, k);
        }
        let grown = h.gd;
        for k in 0..200 {
            assert_eq!(h.remove(k), Some(k));
        }
        assert!(h.merges > 0 && h.gd < grown);
        assert_eq!((h.len(), h.live_buckets()), (0, 1));
        h.check();
    }

    #[test]
    fn an_insert_of_a_present_key_replaces_its_value() {
        let mut h = Extendible::new(8);
        assert_eq!(h.insert(7, 1), None);
        assert_eq!(h.insert(7, 2), Some(1));
        assert_eq!((h.get(7), h.len()), (Some(2), 1));
    }
}
