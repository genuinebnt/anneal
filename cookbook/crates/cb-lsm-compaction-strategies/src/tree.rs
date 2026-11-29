//! The LSM tree: the memtable, flushes, the merge every policy uses, point lookups and range scans, and the structural
//! invariants checked after every flush. What gets merged when is in `compaction.rs`.

use std::collections::{BTreeMap, HashMap};

use crate::bloom::{Bloom, monkey_bits_per_key};
use crate::sst::{Entry, Sst};
use crate::{M, T};

/// How each run's bloom filter is sized.
#[derive(Clone, Copy)]
pub enum FilterMode {
    /// No filters: every run whose key range covers the key costs a read.
    None,
    /// The same number of bits per key in every run.
    Uniform(f64),
    /// Same total memory as `Uniform(b)` over the current data, spent the Monkey way.
    Monkey(f64),
}

/// The compaction policy: what gets merged when (see `compaction.rs`).
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Policy {
    Leveled,
    SizeTiered,
    Lazy,
    Fifo { cap: usize, ttl: Option<u64> },
}

/// Every entry written and read, so the amplifications are counted exactly, not estimated.
#[derive(Clone, Default, Debug)]
pub(crate) struct Stats {
    pub(crate) user_writes: u64,
    pub(crate) flush_written: u64,
    pub(crate) compact_written: u64,
    compact_read: u64,
    compactions: u64,
    pub(crate) table_reads: u64,
    bloom_probes: u64,
    bloom_fp: u64,
    pub(crate) tombstones_dropped: u64,
    pub(crate) tombstones_kept: u64,
    pub(crate) scan_seeks: u64,
    scan_entries: u64,
}

/// An LSM tree of `u64` keys under one compaction policy. A put stores its own sequence number as the value.
#[derive(Clone)]
pub struct Tree {
    pub(crate) policy: Policy,
    mem: BTreeMap<u64, Entry>,
    pub(crate) levels: Vec<Vec<Sst>>,
    pub(crate) seq: u64,
    pub(crate) flushes: u64,
    pub(crate) cutoff: u64, // FIFO: highest seq ever dropped
    pub(crate) dropped_tables: u64,
    mode: FilterMode,
    pub(crate) st: Stats,
}

impl Tree {
    pub fn new(policy: Policy) -> Tree {
        Tree {
            policy,
            mem: BTreeMap::new(),
            levels: vec![Vec::new()],
            seq: 0,
            flushes: 0,
            cutoff: 0,
            dropped_tables: 0,
            mode: FilterMode::Uniform(5.0),
            st: Stats::default(),
        }
    }
    pub(crate) fn cap(i: usize) -> usize {
        M * T.pow(i as u32 + 1)
    }
    fn make_sst(&self, entries: Vec<Entry>) -> Sst {
        let keys: Vec<u64> = entries.iter().map(|e| e.key).collect();
        let bloom = match self.mode {
            FilterMode::Uniform(b) => Bloom::build(&keys, b),
            _ => None, // Monkey/None are applied by `apply_filters` once the shape is known
        };
        Sst {
            min: entries[0].key,
            max: entries.last().unwrap().key,
            min_seq: entries.iter().map(|e| e.seq).min().unwrap(),
            max_seq: entries.iter().map(|e| e.seq).max().unwrap(),
            entries,
            bloom,
        }
    }
    pub(crate) fn runs(&self) -> impl Iterator<Item = &Sst> {
        self.levels.iter().flatten()
    }
    pub fn total_entries(&self) -> usize {
        self.mem.len() + self.runs().map(|s| s.entries.len()).sum::<usize>()
    }
    pub fn apply_filters(&mut self, mode: FilterMode) {
        self.mode = mode;
        let sizes: Vec<usize> = self.runs().map(|s| s.entries.len()).collect();
        let n: usize = sizes.iter().sum();
        let bpk: Vec<f64> = match mode {
            FilterMode::None => vec![0.0; sizes.len()],
            FilterMode::Uniform(b) => vec![b; sizes.len()],
            FilterMode::Monkey(b) => monkey_bits_per_key(&sizes, b * n as f64),
        };
        let mut it = bpk.into_iter();
        for s in self.levels.iter_mut().flatten() {
            s.bloom = Bloom::build(&s.keys(), it.next().unwrap());
        }
    }
    pub fn filter_bits(&self) -> usize {
        self.runs()
            .filter_map(|s| s.bloom.as_ref())
            .map(|b| b.m)
            .sum()
    }

    // ----- writes -----
    pub fn put(&mut self, key: u64) {
        self.write(key, true);
    }
    pub fn delete(&mut self, key: u64) {
        self.write(key, false);
    }
    pub(crate) fn write(&mut self, key: u64, put: bool) -> bool {
        self.seq += 1;
        self.st.user_writes += 1;
        self.mem.insert(
            key,
            Entry {
                key,
                seq: self.seq,
                val: put.then_some(self.seq),
            },
        );
        if self.mem.len() >= M {
            self.flush();
            return true;
        }
        false
    }
    /// Writes the memtable out as a new run and lets the policy place it. The memtable must not be empty.
    pub fn flush(&mut self) {
        let entries: Vec<Entry> = std::mem::take(&mut self.mem).into_values().collect();
        self.st.flush_written += entries.len() as u64;
        self.flushes += 1;
        let s = self.make_sst(entries);
        match self.policy {
            Policy::Leveled => self.leveled_push(0, s),
            Policy::Lazy => self.lazy_push(0, s),
            Policy::SizeTiered => self.tiered_add(s),
            Policy::Fifo { cap, ttl } => self.fifo_add(s, cap, ttl),
        }
    }
    /// A tombstone may go only if no run left in the tree holds an older version of its key.
    fn older_exists(&self, e: &Entry) -> bool {
        self.runs()
            .any(|s| s.covers(e.key) && s.find(e.key).is_some_and(|o| o.seq < e.seq))
    }
    /// Merge runs that have been taken out of the tree; the newest version of each key wins.
    pub(crate) fn merge_to_sst(&mut self, runs: Vec<Sst>) -> Option<Sst> {
        let mut best: BTreeMap<u64, Entry> = BTreeMap::new();
        for e in runs.iter().flat_map(|s| s.entries.iter()) {
            self.st.compact_read += 1;
            best.entry(e.key)
                .and_modify(|b| {
                    if e.seq > b.seq {
                        *b = *e
                    }
                })
                .or_insert(*e);
        }
        let mut out = Vec::with_capacity(best.len());
        for e in best.into_values() {
            if e.val.is_none() {
                if self.older_exists(&e) {
                    self.st.tombstones_kept += 1;
                } else {
                    self.st.tombstones_dropped += 1;
                    continue;
                }
            }
            out.push(e);
        }
        self.st.compactions += 1;
        self.st.compact_written += out.len() as u64;
        (!out.is_empty()).then(|| self.make_sst(out))
    }

    // ----- reads -----
    /// Newest version of `key`. Runs are visited newest-first (by max seq) and the search stops as soon as the best
    /// version found is newer than everything remaining. A run costs one table read only if range and bloom admit the key.
    fn lookup(&mut self, key: u64, count: bool) -> Option<Entry> {
        if let Some(e) = self.mem.get(&key) {
            return Some(*e);
        }
        let mut cands: Vec<(u64, usize, usize)> = Vec::new();
        for (l, lv) in self.levels.iter().enumerate() {
            for (i, s) in lv.iter().enumerate() {
                if s.covers(key) {
                    cands.push((s.max_seq, l, i));
                }
            }
        }
        cands.sort_unstable_by_key(|c| std::cmp::Reverse(c.0));
        let mut best: Option<Entry> = None;
        for (max_seq, l, i) in cands {
            if best.is_some_and(|b| b.seq > max_seq) {
                break;
            }
            let s = &self.levels[l][i];
            if let Some(b) = &s.bloom {
                if count {
                    self.st.bloom_probes += 1;
                }
                if !b.maybe(key) {
                    continue;
                }
            }
            if count {
                self.st.table_reads += 1;
            }
            match s.find(key) {
                Some(e) if best.is_none_or(|b| e.seq > b.seq) => best = Some(e),
                Some(_) => {}
                None => {
                    if count && s.bloom.is_some() {
                        self.st.bloom_fp += 1;
                    }
                }
            }
        }
        best
    }
    pub fn get(&mut self, key: u64) -> Option<u64> {
        self.lookup(key, true).and_then(|e| e.val)
    }
    pub(crate) fn peek(&mut self, key: u64) -> Option<u64> {
        self.lookup(key, false).and_then(|e| e.val)
    }
    /// Range scan [lo, hi]: every overlapping run costs a seek; entries in range are read.
    pub fn scan(&mut self, lo: u64, hi: u64, count: bool) -> Vec<(u64, u64)> {
        let mut best: BTreeMap<u64, Entry> =
            self.mem.range(lo..=hi).map(|(&k, &e)| (k, e)).collect();
        for s in self.levels.iter().flatten() {
            if s.max < lo || s.min > hi {
                continue;
            }
            let a = s.entries.partition_point(|e| e.key < lo);
            let b = s.entries.partition_point(|e| e.key <= hi);
            if count {
                self.st.scan_seeks += 1;
                self.st.scan_entries += (b - a) as u64;
            }
            for e in &s.entries[a..b] {
                best.entry(e.key)
                    .and_modify(|x| {
                        if e.seq > x.seq {
                            *x = *e
                        }
                    })
                    .or_insert(*e);
            }
        }
        best.into_values()
            .filter_map(|e| e.val.map(|v| (e.key, v)))
            .collect()
    }
    pub fn tombstones(&self) -> usize {
        self.runs()
            .flat_map(|s| s.entries.iter())
            .filter(|e| e.val.is_none())
            .count()
            + self.mem.values().filter(|e| e.val.is_none()).count()
    }
    pub fn run_count(&self) -> usize {
        self.runs().count()
    }

    pub(crate) fn check_invariants(&self) {
        let mut seen: HashMap<(u64, u64), ()> = HashMap::new();
        for s in self.runs() {
            assert!(
                s.entries.windows(2).all(|w| w[0].key < w[1].key),
                "run not strictly sorted"
            );
            assert_eq!(
                (s.min, s.max),
                (s.entries[0].key, s.entries.last().unwrap().key)
            );
            assert!(
                s.entries
                    .iter()
                    .all(|e| s.min_seq <= e.seq && e.seq <= s.max_seq)
            );
            for e in &s.entries {
                assert!(
                    seen.insert((e.key, e.seq), ()).is_none(),
                    "version stored twice"
                );
            }
        }
        match self.policy {
            Policy::Leveled => {
                for (i, l) in self.levels.iter().enumerate() {
                    assert!(l.len() <= 1, "leveled: one run per level");
                    assert!(l.iter().all(|s| s.entries.len() <= Tree::cap(i)));
                }
            }
            Policy::Lazy => {
                let last = self.levels.iter().rposition(|l| !l.is_empty()).unwrap_or(0);
                for (i, l) in self.levels.iter().enumerate() {
                    if i == last {
                        assert!(l.len() <= 1 && l.iter().all(|s| s.entries.len() <= Tree::cap(i)));
                    } else {
                        assert!(l.len() < T, "lazy: tiered levels hold < T runs");
                    }
                }
            }
            Policy::SizeTiered => assert!(
                self.pick_bucket().is_none(),
                "a compactable bucket was left behind"
            ),
            Policy::Fifo { cap, .. } => assert!(
                self.levels[0].len() <= 1
                    || self.levels[0]
                        .iter()
                        .map(|s| s.entries.len())
                        .sum::<usize>()
                        <= cap
            ),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tombstone_hides_the_older_value_in_a_deeper_run() {
        let mut t = Tree::new(Policy::Leveled);
        t.put(42);
        t.flush();
        assert!(t.get(42).is_some());
        t.delete(42);
        assert_eq!(t.get(42), None, "the tombstone in the memtable wins");
        t.flush();
        assert_eq!(t.get(42), None, "and still wins once flushed");
        t.check_invariants();
    }

    #[test]
    fn a_scan_returns_the_newest_version_of_each_key_once() {
        let mut t = Tree::new(Policy::SizeTiered);
        for round in 0..3 {
            for k in [10, 20, 30] {
                t.put(k + round % 2); // 10, 20, 30 then 11, 21, 31 then 10, 20, 30 again
            }
            t.flush();
        }
        let got = t.scan(0, 100, false);
        let keys: Vec<u64> = got.iter().map(|&(k, _)| k).collect();
        assert_eq!(keys, vec![10, 11, 20, 21, 30, 31]);
        assert!(got[0].1 > got[1].1, "key 10 was written again after key 11");
    }
}
