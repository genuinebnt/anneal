//! One fixed-shape index (`LEAVES` leaves, each covering `SPAN` keys, at most `CAP` keys per leaf, no splits) with three
//! synchronization schemes. It models the latching of a B+tree's leaf level, not a whole tree.

use std::sync::atomic::{fence, AtomicU32, AtomicU64, Ordering::*};
use std::sync::{Mutex, RwLock};

pub const CAP: usize = 32;
pub const SPAN: u64 = 256;
pub const LEAVES: usize = 4096;

pub trait Index: Sync {
    fn get(&self, k: u64) -> Option<u64>;
    /// Replace the value of an existing key; false if the key is absent or the leaf is full.
    fn update(&self, k: u64, v: u64) -> bool;
    /// Add a key (its leaf has room) or replace its value.
    fn upsert(&self, k: u64, v: u64) -> bool;
}

fn leaf_of(k: u64) -> usize {
    ((k / SPAN) as usize) % LEAVES
}

#[derive(Clone, Copy)]
struct Plain {
    len: usize,
    keys: [u64; CAP],
    vals: [u64; CAP],
}

impl Plain {
    fn new() -> Plain {
        Plain { len: 0, keys: [0; CAP], vals: [0; CAP] }
    }
    fn find(&self, k: u64) -> Result<usize, usize> {
        self.keys[..self.len].binary_search(&k)
    }
    fn upsert(&mut self, k: u64, v: u64, allow_insert: bool) -> bool {
        match self.find(k) {
            Ok(i) => {
                self.vals[i] = v;
                true
            }
            Err(i) if allow_insert && self.len < CAP => {
                self.keys.copy_within(i..self.len, i + 1);
                self.vals.copy_within(i..self.len, i + 1);
                self.keys[i] = k;
                self.vals[i] = v;
                self.len += 1;
                true
            }
            Err(_) => false,
        }
    }
}

pub struct GlobalMutex(Mutex<Vec<Plain>>);
pub struct LeafRw(Vec<RwLock<Plain>>);

impl GlobalMutex {
    pub fn new() -> Self {
        GlobalMutex(Mutex::new(vec![Plain::new(); LEAVES]))
    }
}
impl LeafRw {
    pub fn new() -> Self {
        LeafRw((0..LEAVES).map(|_| RwLock::new(Plain::new())).collect())
    }
}

impl Index for GlobalMutex {
    fn get(&self, k: u64) -> Option<u64> {
        let g = self.0.lock().unwrap();
        let l = &g[leaf_of(k)];
        l.find(k).ok().map(|i| l.vals[i])
    }
    fn update(&self, k: u64, v: u64) -> bool {
        self.0.lock().unwrap()[leaf_of(k)].upsert(k, v, false)
    }
    fn upsert(&self, k: u64, v: u64) -> bool {
        self.0.lock().unwrap()[leaf_of(k)].upsert(k, v, true)
    }
}

impl Index for LeafRw {
    fn get(&self, k: u64) -> Option<u64> {
        let l = self.0[leaf_of(k)].read().unwrap();
        l.find(k).ok().map(|i| l.vals[i])
    }
    fn update(&self, k: u64, v: u64) -> bool {
        self.0[leaf_of(k)].write().unwrap().upsert(k, v, false)
    }
    fn upsert(&self, k: u64, v: u64) -> bool {
        self.0[leaf_of(k)].write().unwrap().upsert(k, v, true)
    }
}

/// A leaf with a version word: odd while a writer is inside. Readers take no lock and write nothing: they read, then check
/// the version did not move. All fields are atomics, so a torn read is a retry and never undefined behaviour.
#[repr(align(128))]
struct OLeaf {
    version: AtomicU64,
    len: AtomicU32,
    keys: [AtomicU64; CAP],
    vals: [AtomicU64; CAP],
}

pub struct Optimistic {
    leaves: Vec<OLeaf>,
    pub retries: AtomicU64,
}

impl Optimistic {
    pub fn new() -> Self {
        let leaves = (0..LEAVES)
            .map(|_| OLeaf { version: AtomicU64::new(0), len: AtomicU32::new(0), keys: std::array::from_fn(|_| AtomicU64::new(0)), vals: std::array::from_fn(|_| AtomicU64::new(0)) })
            .collect();
        Optimistic { leaves, retries: AtomicU64::new(0) }
    }

    fn lock(&self, l: &OLeaf) -> u64 {
        loop {
            let v = l.version.load(Relaxed);
            if v & 1 == 0 && l.version.compare_exchange_weak(v, v + 1, Acquire, Relaxed).is_ok() {
                fence(Release); // the data stores below must not move above the odd version
                return v;
            }
            std::hint::spin_loop();
        }
    }

    fn write(&self, k: u64, v: u64, allow_insert: bool) -> bool {
        let l = &self.leaves[leaf_of(k)];
        let ver = self.lock(l);
        let len = l.len.load(Relaxed) as usize;
        let mut pos = len;
        let mut found = false;
        for i in 0..len {
            let x = l.keys[i].load(Relaxed);
            if x >= k {
                pos = i;
                found = x == k;
                break;
            }
        }
        let ok = if found {
            l.vals[pos].store(v, Relaxed);
            true
        } else if allow_insert && len < CAP {
            for i in (pos..len).rev() {
                l.keys[i + 1].store(l.keys[i].load(Relaxed), Relaxed);
                l.vals[i + 1].store(l.vals[i].load(Relaxed), Relaxed);
            }
            l.keys[pos].store(k, Relaxed);
            l.vals[pos].store(v, Relaxed);
            l.len.store(len as u32 + 1, Relaxed);
            true
        } else {
            false
        };
        l.version.store(ver + 2, Release);
        ok
    }
}

impl Optimistic {
    /// Keep only the keys of the leaf holding `any_key` for which `keep` is true (a compacting delete).
    pub fn retain(&self, any_key: u64, keep: impl Fn(u64) -> bool) {
        let l = &self.leaves[leaf_of(any_key)];
        let ver = self.lock(l);
        let len = l.len.load(Relaxed) as usize;
        let mut out = 0;
        for i in 0..len {
            let (k, v) = (l.keys[i].load(Relaxed), l.vals[i].load(Relaxed));
            if keep(k) {
                l.keys[out].store(k, Relaxed);
                l.vals[out].store(v, Relaxed);
                out += 1;
            }
        }
        l.len.store(out as u32, Relaxed);
        l.version.store(ver + 2, Release);
    }
}

impl Index for Optimistic {
    fn get(&self, k: u64) -> Option<u64> {
        let l = &self.leaves[leaf_of(k)];
        loop {
            let v1 = l.version.load(Acquire);
            if v1 & 1 == 1 {
                self.retries.fetch_add(1, Relaxed);
                std::hint::spin_loop();
                continue;
            }
            let len = (l.len.load(Relaxed) as usize).min(CAP);
            let mut out = None;
            for i in 0..len {
                let x = l.keys[i].load(Relaxed);
                if x >= k {
                    if x == k {
                        out = Some(l.vals[i].load(Relaxed));
                    }
                    break;
                }
            }
            fence(Acquire);
            if l.version.load(Relaxed) == v1 {
                return out;
            }
            self.retries.fetch_add(1, Relaxed);
        }
    }
    fn update(&self, k: u64, v: u64) -> bool {
        self.write(k, v, false)
    }
    fn upsert(&self, k: u64, v: u64) -> bool {
        self.write(k, v, true)
    }
}
