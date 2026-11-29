//! Linear hashing (Litwin): no directory. A split pointer names the next bucket to split, whichever bucket overflowed,
//! and splits are triggered by the load factor, so the file grows one bucket at a time. Some lookups walk an overflow
//! page.

use crate::{DynHash, Item, mix};

pub struct Linear {
    pub(crate) cap: usize,
    n0: usize,
    pub(crate) level: u32,
    pub(crate) next: usize,
    pub(crate) buckets: Vec<Vec<Item>>, // a bucket's overflow pages are modelled by len/cap
    pub(crate) len: usize,
    max_load: f64,
    min_load: f64,
    pub(crate) splits: u64,
    pub(crate) merges: u64,
}
impl Linear {
    pub fn new(cap: usize) -> Self {
        let n0 = 4;
        Linear {
            cap,
            n0,
            level: 0,
            next: 0,
            buckets: vec![vec![]; n0],
            len: 0,
            max_load: 0.8,
            min_load: 0.35,
            splits: 0,
            merges: 0,
        }
    }
    fn addr(&self, h: u64) -> usize {
        let m = (self.n0 << self.level) as u64;
        let a = (h % m) as usize;
        // Buckets before the split pointer were already split this round: they use one more hash bit.
        if a < self.next {
            (h % (2 * m)) as usize
        } else {
            a
        }
    }
    fn load(&self) -> f64 {
        self.len as f64 / (self.buckets.len() * self.cap) as f64
    }
    fn split_next(&mut self) {
        let m = self.n0 << self.level;
        let old = std::mem::take(&mut self.buckets[self.next]);
        self.buckets.push(vec![]);
        for it in old {
            let a = (mix(it.0) % (2 * m) as u64) as usize;
            self.buckets[a].push(it);
        }
        self.next += 1;
        if self.next == m {
            self.level += 1;
            self.next = 0;
        }
        self.splits += 1;
    }
    fn merge_last(&mut self) {
        if self.next == 0 {
            self.level -= 1;
            self.next = self.n0 << self.level;
        }
        self.next -= 1;
        let moved = self.buckets.pop().unwrap();
        self.buckets[self.next].extend(moved);
        self.merges += 1;
    }
    pub(crate) fn pages(&self) -> usize {
        self.buckets
            .iter()
            .map(|b| b.len().div_ceil(self.cap).max(1))
            .sum()
    }
    pub(crate) fn overflow_pages(&self) -> usize {
        self.pages() - self.buckets.len()
    }
    /// Page reads a lookup of `k` costs: primary page plus the overflow pages scanned before finding it (or all of them).
    pub(crate) fn lookup_pages(&self, k: u64) -> usize {
        let b = &self.buckets[self.addr(mix(k))];
        let found = b.iter().position(|it| it.0 == k).map_or(b.len(), |p| p + 1);
        found.div_ceil(self.cap).max(1)
    }
}
impl DynHash for Linear {
    fn get(&self, k: u64) -> Option<u64> {
        self.buckets[self.addr(mix(k))]
            .iter()
            .find(|it| it.0 == k)
            .map(|it| it.1)
    }
    fn insert(&mut self, k: u64, v: u64) -> Option<u64> {
        let a = self.addr(mix(k));
        if let Some(it) = self.buckets[a].iter_mut().find(|it| it.0 == k) {
            return Some(std::mem::replace(&mut it.1, v));
        }
        self.buckets[a].push((k, v));
        self.len += 1;
        while self.load() > self.max_load {
            self.split_next();
        }
        None
    }
    fn remove(&mut self, k: u64) -> Option<u64> {
        let a = self.addr(mix(k));
        let pos = self.buckets[a].iter().position(|it| it.0 == k)?;
        let (_, v) = self.buckets[a].swap_remove(pos);
        self.len -= 1;
        while self.load() < self.min_load && self.buckets.len() > self.n0 {
            self.merge_last();
        }
        Some(v)
    }
    fn len(&self) -> usize {
        self.len
    }
    fn check(&self) {
        assert_eq!(self.buckets.len(), (self.n0 << self.level) + self.next);
        for (i, b) in self.buckets.iter().enumerate() {
            assert!(
                b.iter().all(|it| self.addr(mix(it.0)) == i),
                "entry in the wrong bucket"
            );
        }
        assert_eq!(self.len, self.buckets.iter().map(Vec::len).sum::<usize>());
    }
    fn items(&self) -> Vec<Item> {
        self.buckets.iter().flatten().copied().collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_split_pointer_walks_the_buckets_in_order() {
        let mut h = Linear::new(4);
        let mut pointers = vec![h.next];
        for k in 0..60 {
            h.insert(k, k);
            if *pointers.last().unwrap() != h.next {
                pointers.push(h.next);
            }
        }
        // 0, 1, 2, 3 in round 0, then a new round over twice as many buckets.
        assert_eq!(&pointers[..4], &[0, 1, 2, 3]);
        assert_eq!(h.buckets.len(), (h.n0 << h.level) + h.next);
        h.check();
    }

    #[test]
    fn the_file_grows_one_bucket_per_split() {
        let mut h = Linear::new(8);
        for k in 0..1000 {
            h.insert(k, k);
        }
        assert_eq!(h.buckets.len() as u64, 4 + h.splits);
        assert!(h.load() <= h.max_load);
    }

    #[test]
    fn deleting_everything_shrinks_back_to_the_first_buckets() {
        let mut h = Linear::new(8);
        (0..500).for_each(|k| _ = h.insert(k, k));
        (0..500).for_each(|k| assert_eq!(h.remove(k), Some(k)));
        assert_eq!((h.len(), h.buckets.len()), (0, 4));
    }
}
