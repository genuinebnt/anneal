//! The buffer cache: LRU, write-back, with dirty tracking. Dirty blocks belong to the open transaction and are
//! never evicted (no-steal), so nothing reaches the disk before the journal has it.

use std::collections::HashMap;

use crate::block::{Block, zero_block};
use crate::device::BlockDevice;
use crate::errors::R;

struct CEntry {
    data: Box<Block>,
    dirty: bool,
    stamp: u64,
}
pub(crate) struct Cache<D> {
    pub(crate) dev: D,
    cap: usize,
    map: HashMap<u64, CEntry>,
    tick: u64,
    pub(crate) hits: u64,
    pub(crate) misses: u64,
    pub(crate) writebacks: u64,
}
impl<D: BlockDevice> Cache<D> {
    pub(crate) fn new(dev: D, cap: usize) -> Self {
        Cache {
            dev,
            cap,
            map: HashMap::new(),
            tick: 0,
            hits: 0,
            misses: 0,
            writebacks: 0,
        }
    }
    pub(crate) fn read(&mut self, n: u64) -> R<Box<Block>> {
        self.tick += 1;
        if let Some(e) = self.map.get_mut(&n) {
            e.stamp = self.tick;
            self.hits += 1;
            return Ok(e.data.clone());
        }
        self.misses += 1;
        let mut b = zero_block();
        self.dev.read_block(n, &mut b)?;
        self.map.insert(
            n,
            CEntry {
                data: b.clone(),
                dirty: false,
                stamp: self.tick,
            },
        );
        self.evict();
        Ok(b)
    }
    pub(crate) fn write(&mut self, n: u64, b: &Block) {
        self.tick += 1;
        self.map.insert(
            n,
            CEntry {
                data: Box::new(*b),
                dirty: true,
                stamp: self.tick,
            },
        );
        self.evict();
    }
    fn evict(&mut self) {
        while self.map.len() > self.cap {
            let victim = self
                .map
                .iter()
                .filter(|(_, e)| !e.dirty)
                .min_by_key(|(_, e)| e.stamp)
                .map(|(k, _)| *k);
            match victim {
                Some(k) => {
                    self.map.remove(&k);
                }
                None => break, // everything is dirty: the cache temporarily exceeds its capacity
            }
        }
    }
    pub(crate) fn dirty_list(&self) -> Vec<(u64, Box<Block>)> {
        let mut v: Vec<_> = self
            .map
            .iter()
            .filter(|(_, e)| e.dirty)
            .map(|(k, e)| (*k, e.data.clone()))
            .collect();
        v.sort_by_key(|(k, _)| *k);
        v
    }
    /// write-back: push every dirty block to the device (home location) and mark it clean
    pub(crate) fn flush_dirty(&mut self) -> R<()> {
        let mut keys: Vec<u64> = self
            .map
            .iter()
            .filter(|(_, e)| e.dirty)
            .map(|(k, _)| *k)
            .collect();
        keys.sort();
        for k in keys {
            let e = self.map.get_mut(&k).unwrap();
            self.dev.write_block(k, &e.data)?;
            e.dirty = false;
            self.writebacks += 1;
        }
        self.evict();
        Ok(())
    }
    pub(crate) fn discard_dirty(&mut self) {
        self.map.retain(|_, e| !e.dirty);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::device::MemDisk;

    #[test]
    fn dirty_blocks_are_never_evicted_and_reach_the_device_only_on_flush() {
        let mut c = Cache::new(MemDisk::new(8), 2);
        for n in 0..4 {
            c.write(n, &[n as u8 + 1; crate::block::BS]);
        }
        assert_eq!(
            c.map.len(),
            4,
            "no-steal: the cache grows past its capacity"
        );
        let mut b = zero_block();
        c.dev.read_block(3, &mut b).unwrap();
        assert_eq!(b[0], 0, "nothing was written back yet");
        c.flush_dirty().unwrap();
        c.dev.read_block(3, &mut b).unwrap();
        assert_eq!((b[0], c.writebacks), (4, 4));
        assert_eq!(c.map.len(), 2, "clean again, so back to its capacity");
    }

    #[test]
    fn the_least_recently_used_clean_block_goes_first() {
        let mut c = Cache::new(MemDisk::new(8), 2);
        c.read(0).unwrap();
        c.read(1).unwrap();
        c.read(0).unwrap(); // block 0 is now the most recent
        c.read(2).unwrap(); // evicts block 1
        assert!(c.map.contains_key(&0) && c.map.contains_key(&2) && !c.map.contains_key(&1));
        assert_eq!((c.hits, c.misses), (1, 3));
    }
}
