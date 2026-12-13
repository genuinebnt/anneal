//! Clock eviction with a batch size, over a model disk that counts its calls. When the pool needs a frame and none is free it
//! evicts `batch` victims at once. A dirty victim must be written back; with a batch, the dirty victims are sorted by page id
//! and neighbouring pages go out as one write call, so the number of write calls (the expensive thing on a disk) falls. The
//! price is a lower hit rate when the batch is a large share of the pool.

use std::collections::HashMap;

#[derive(Default, Debug, Clone, Copy, PartialEq)]
pub struct Stats {
    pub hits: u64,
    pub misses: u64,
    pub disk_reads: u64,
    /// Write calls issued (one per run of consecutive page ids).
    pub write_calls: u64,
    pub pages_written: u64,
    /// Times the eviction path ran (each would take the pool's eviction lock).
    pub eviction_rounds: u64,
}

pub struct EvictPool {
    capacity: usize,
    batch: usize,
    map: HashMap<usize, usize>, // page -> frame
    page_of: Vec<Option<usize>>,
    value: Vec<u64>,
    dirty: Vec<bool>,
    referenced: Vec<bool>,
    free: Vec<usize>,
    hand: usize,
    disk: Vec<u64>,
    pub stats: Stats,
}

impl EvictPool {
    pub fn new(capacity: usize, batch: usize, disk_pages: usize) -> EvictPool {
        EvictPool {
            capacity,
            batch: batch.clamp(1, capacity.max(1)),
            map: HashMap::new(),
            page_of: vec![None; capacity],
            value: vec![0; capacity],
            dirty: vec![false; capacity],
            referenced: vec![false; capacity],
            free: (0..capacity).rev().collect(),
            hand: 0,
            disk: vec![0; disk_pages],
            stats: Stats::default(),
        }
    }

    fn evict_batch(&mut self) {
        self.stats.eviction_rounds += 1;
        let mut victims = Vec::with_capacity(self.batch);
        // Second-chance sweep: skip and clear referenced frames, take unreferenced resident frames.
        while victims.len() < self.batch {
            let f = self.hand;
            self.hand = (self.hand + 1) % self.capacity;
            if self.page_of[f].is_none() || victims.contains(&f) {
                continue;
            }
            if self.referenced[f] {
                self.referenced[f] = false;
            } else {
                victims.push(f);
            }
        }
        // Write back dirty victims, neighbouring pages in one call.
        let mut dirty: Vec<(usize, usize)> = victims.iter().filter(|&&f| self.dirty[f]).map(|&f| (self.page_of[f].unwrap(), f)).collect();
        dirty.sort();
        let mut prev: Option<usize> = None;
        for &(pid, f) in &dirty {
            if prev.map_or(true, |p| p + 1 != pid) {
                self.stats.write_calls += 1;
            }
            self.stats.pages_written += 1;
            self.disk[pid] = self.value[f];
            prev = Some(pid);
        }
        for f in victims {
            self.map.remove(&self.page_of[f].unwrap());
            self.page_of[f] = None;
            self.dirty[f] = false;
            self.free.push(f);
        }
    }

    fn fix(&mut self, pid: usize) -> usize {
        if let Some(&f) = self.map.get(&pid) {
            self.stats.hits += 1;
            self.referenced[f] = true;
            return f;
        }
        self.stats.misses += 1;
        if self.free.is_empty() {
            self.evict_batch();
        }
        let f = self.free.pop().unwrap();
        self.stats.disk_reads += 1;
        self.value[f] = self.disk[pid];
        self.page_of[f] = Some(pid);
        self.dirty[f] = false;
        self.referenced[f] = true;
        self.map.insert(pid, f);
        f
    }

    pub fn read(&mut self, pid: usize) -> u64 {
        let f = self.fix(pid);
        self.value[f]
    }

    pub fn write(&mut self, pid: usize, v: u64) {
        let f = self.fix(pid);
        self.value[f] = v;
        self.dirty[f] = true;
    }

    /// Write back everything dirty (a checkpoint), in one sorted pass.
    pub fn flush(&mut self) {
        let mut dirty: Vec<(usize, usize)> = (0..self.capacity).filter(|&f| self.dirty[f]).map(|f| (self.page_of[f].unwrap(), f)).collect();
        dirty.sort();
        for (pid, f) in dirty {
            self.disk[pid] = self.value[f];
            self.dirty[f] = false;
        }
    }

    pub fn disk(&self) -> &[u64] {
        &self.disk
    }
}
