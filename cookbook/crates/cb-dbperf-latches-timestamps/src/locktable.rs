//! A lock table keyed by record id, split into shards. Locks never block inside the table: a failed try returns false
//! and the caller decides to retry or abort, so the table itself cannot deadlock.

use crate::Padded;
use std::collections::HashMap;
use std::sync::Mutex;

#[derive(Default, Clone, Copy)]
struct State {
    readers: u32,
    writer: bool,
}

pub struct LockTable {
    shards: Vec<Padded<Mutex<HashMap<u64, State>>>>,
}

fn h(k: u64) -> u64 {
    let mut x = k.wrapping_mul(0x9E37_79B9_7F4A_7C15);
    x ^= x >> 29;
    x
}

impl LockTable {
    pub fn new(shards: usize) -> Self {
        LockTable { shards: (0..shards.max(1)).map(|_| Padded(Mutex::new(HashMap::new()))).collect() }
    }
    fn shard(&self, k: u64) -> &Mutex<HashMap<u64, State>> {
        &self.shards[(h(k) % self.shards.len() as u64) as usize].0
    }
    pub fn try_shared(&self, k: u64) -> bool {
        let mut m = self.shard(k).lock().unwrap();
        let s = m.entry(k).or_default();
        if s.writer {
            return false;
        }
        s.readers += 1;
        true
    }
    pub fn try_exclusive(&self, k: u64) -> bool {
        let mut m = self.shard(k).lock().unwrap();
        let s = m.entry(k).or_default();
        if s.writer || s.readers > 0 {
            return false;
        }
        s.writer = true;
        true
    }
    pub fn release_shared(&self, k: u64) {
        let mut m = self.shard(k).lock().unwrap();
        let s = m.get_mut(&k).expect("release of a lock not held");
        assert!(s.readers > 0);
        s.readers -= 1;
        if s.readers == 0 && !s.writer {
            m.remove(&k);
        }
    }
    pub fn release_exclusive(&self, k: u64) {
        let mut m = self.shard(k).lock().unwrap();
        let s = m.get_mut(&k).expect("release of a lock not held");
        assert!(s.writer);
        m.remove(&k);
    }
    pub fn entries(&self) -> usize {
        self.shards.iter().map(|s| s.0.lock().unwrap().len()).sum()
    }
}
