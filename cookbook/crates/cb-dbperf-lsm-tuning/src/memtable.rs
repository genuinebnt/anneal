//! Two memtables: an ordered map, and an append log with a hash index that sorts only when flushed.

use std::collections::{BTreeMap, HashMap};

pub trait Memtable {
    fn put(&mut self, k: u64, v: Vec<u8>);
    fn get(&self, k: u64) -> Option<&Vec<u8>>;
    fn len(&self) -> usize;
    fn is_empty(&self) -> bool {
        self.len() == 0
    }
    /// Entries in key order, the newest value of each key.
    fn drain_sorted(&mut self) -> Vec<(u64, Vec<u8>)>;
}

#[derive(Default)]
pub struct Ordered(BTreeMap<u64, Vec<u8>>);

impl Memtable for Ordered {
    fn put(&mut self, k: u64, v: Vec<u8>) {
        self.0.insert(k, v);
    }
    fn get(&self, k: u64) -> Option<&Vec<u8>> {
        self.0.get(&k)
    }
    fn len(&self) -> usize {
        self.0.len()
    }
    fn drain_sorted(&mut self) -> Vec<(u64, Vec<u8>)> {
        std::mem::take(&mut self.0).into_iter().collect()
    }
}

#[derive(Default)]
pub struct HashLog {
    log: Vec<(u64, Vec<u8>)>,
    idx: HashMap<u64, usize>,
}

impl Memtable for HashLog {
    fn put(&mut self, k: u64, v: Vec<u8>) {
        self.idx.insert(k, self.log.len());
        self.log.push((k, v));
    }
    fn get(&self, k: u64) -> Option<&Vec<u8>> {
        self.idx.get(&k).map(|&i| &self.log[i].1)
    }
    fn len(&self) -> usize {
        self.idx.len()
    }
    fn drain_sorted(&mut self) -> Vec<(u64, Vec<u8>)> {
        let idx = std::mem::take(&mut self.idx);
        let log = std::mem::take(&mut self.log);
        let mut live: Vec<(u64, Vec<u8>)> = log.into_iter().enumerate().filter(|(i, (k, _))| idx[k] == *i).map(|(_, e)| e).collect();
        live.sort_unstable_by_key(|e| e.0);
        live
    }
}
