//! A small leveled LSM tree over u64 keys that counts every byte it writes and reads.

use crate::vlog::Key;
use std::collections::BTreeMap;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Entry {
    Inline(Vec<u8>),
    /// Where the value's record starts in the value log, and how long the value is.
    Ptr { off: u64, len: u32 },
    Tomb,
}

/// An entry's size in a table: 8-byte key, 1-byte tag, then the value, or the 12-byte pointer.
pub const KEY_BYTES: u64 = 9;
impl Entry {
    pub fn bytes(&self) -> u64 {
        KEY_BYTES
            + match self {
                Entry::Inline(v) => 4 + v.len() as u64,
                Entry::Ptr { .. } => 12,
                Entry::Tomb => 0,
            }
    }
}

type Run = Vec<(Key, Entry)>;

fn run_bytes(r: &Run) -> u64 {
    r.iter().map(|(_, e)| e.bytes()).sum()
}

#[derive(Clone, Copy, Debug)]
pub struct Config {
    pub mem_limit: u64,
    /// How many level-0 runs accumulate before they are merged into level 1.
    pub l0_runs: usize,
    /// Capacity of level 1 in bytes; each deeper level holds `ratio` times more.
    pub base_cap: u64,
    pub ratio: u64,
}

impl Config {
    pub fn tiny() -> Config {
        Config { mem_limit: 512, l0_runs: 2, base_cap: 2048, ratio: 4 }
    }
    pub fn bench() -> Config {
        Config { mem_limit: 1 << 20, l0_runs: 4, base_cap: 8 << 20, ratio: 10 }
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct LsmStats {
    pub bytes_written: u64,
    pub bytes_read: u64,
    pub compactions: u64,
}

#[derive(Clone)]
pub struct Lsm {
    pub cfg: Config,
    pub mem: BTreeMap<Key, Entry>,
    pub mem_bytes: u64,
    /// Level-0 runs, oldest first. They overlap each other.
    pub l0: Vec<Run>,
    /// Levels 1, 2, ...: one sorted run each, no overlap within a level.
    pub levels: Vec<Run>,
    /// The value-log offset up to which every record is in a table (not just the memtable).
    pub flushed_head: u64,
    pub stats: LsmStats,
}

fn merge(newer: &Run, older: &Run, drop_tombs: bool) -> Run {
    let (mut i, mut j) = (0, 0);
    let mut out = Vec::with_capacity(newer.len() + older.len());
    while i < newer.len() || j < older.len() {
        let take_new = j >= older.len() || (i < newer.len() && newer[i].0 <= older[j].0);
        let item = if take_new {
            if j < older.len() && newer[i].0 == older[j].0 {
                j += 1; // the older version of the same key is shadowed
            }
            i += 1;
            &newer[i - 1]
        } else {
            j += 1;
            &older[j - 1]
        };
        if !(drop_tombs && item.1 == Entry::Tomb) {
            out.push(item.clone());
        }
    }
    out
}

impl Lsm {
    pub fn new(cfg: Config) -> Lsm {
        Lsm { cfg, mem: BTreeMap::new(), mem_bytes: 0, l0: vec![], levels: vec![], flushed_head: 0, stats: LsmStats::default() }
    }

    pub fn put(&mut self, k: Key, e: Entry) {
        let add = e.bytes();
        if let Some(old) = self.mem.insert(k, e) {
            self.mem_bytes -= old.bytes();
        }
        self.mem_bytes += add;
    }

    pub fn full(&self) -> bool {
        self.mem_bytes >= self.cfg.mem_limit
    }

    /// The newest entry for a key, including a tombstone.
    pub fn get(&self, k: Key) -> Option<Entry> {
        if let Some(e) = self.mem.get(&k) {
            return Some(e.clone());
        }
        let find = |r: &Run| r.binary_search_by_key(&k, |x| x.0).ok().map(|i| r[i].1.clone());
        self.l0.iter().rev().find_map(find).or_else(|| self.levels.iter().find_map(find))
    }

    /// Write the memtable as a level-0 run, record how far into the value log it covers, and compact if a level is over its limit.
    pub fn flush(&mut self, head: u64) {
        if !self.mem.is_empty() {
            let run: Run = std::mem::take(&mut self.mem).into_iter().collect();
            self.mem_bytes = 0;
            self.stats.bytes_written += run_bytes(&run);
            self.l0.push(run);
        }
        self.flushed_head = head;
        if self.l0.len() >= self.cfg.l0_runs {
            self.compact_l0();
        }
        let mut i = 0;
        while i < self.levels.len() {
            if run_bytes(&self.levels[i]) > self.cfg.base_cap * self.cfg.ratio.pow(i as u32) {
                self.compact_level(i);
            }
            i += 1;
        }
    }

    fn account(&mut self, inputs: &[&Run], out: &Run) {
        self.stats.compactions += 1;
        self.stats.bytes_read += inputs.iter().map(|r| run_bytes(r)).sum::<u64>();
        self.stats.bytes_written += run_bytes(out);
    }

    fn compact_l0(&mut self) {
        let mut newer: Run = vec![];
        for r in self.l0.iter().rev() {
            newer = merge(&newer, r, false); // later (newer) runs win over earlier ones
        }
        let l0 = std::mem::take(&mut self.l0);
        let old = self.levels.first().cloned().unwrap_or_default();
        let last = self.levels.len() <= 1;
        let out = merge(&newer, &old, last);
        let mut inputs: Vec<&Run> = l0.iter().collect();
        inputs.push(&old);
        self.account(&inputs, &out);
        if self.levels.is_empty() {
            self.levels.push(out);
        } else {
            self.levels[0] = out;
        }
    }

    fn compact_level(&mut self, i: usize) {
        let upper = std::mem::take(&mut self.levels[i]);
        if i + 1 == self.levels.len() {
            self.levels.push(vec![]);
        }
        let lower = std::mem::take(&mut self.levels[i + 1]);
        let last = i + 2 == self.levels.len();
        let out = merge(&upper, &lower, last);
        self.account(&[&upper, &lower], &out);
        self.levels[i + 1] = out;
    }

    /// The first `n` live entries with key at least `start`, in key order: a merge of the memtable, the level-0 runs, and the levels,
    /// with the newest version of each key winning and tombstones hiding older versions.
    pub fn scan(&self, start: Key, n: usize) -> Vec<(Key, Entry)> {
        let mem: Run = self.mem.range(start..).map(|(k, e)| (*k, e.clone())).collect();
        let mut sources: Vec<&Run> = vec![&mem];
        sources.extend(self.l0.iter().rev());
        sources.extend(self.levels.iter());
        let mut pos: Vec<usize> = sources.iter().map(|r| r.partition_point(|x| x.0 < start)).collect();
        let mut out = vec![];
        while out.len() < n {
            let Some(k) = sources.iter().zip(&pos).filter_map(|(r, &p)| r.get(p).map(|x| x.0)).min() else { break };
            let mut winner = None;
            for (s, r) in sources.iter().enumerate() {
                if r.get(pos[s]).is_some_and(|x| x.0 == k) {
                    if winner.is_none() {
                        winner = Some(r[pos[s]].1.clone()); // sources are ordered newest first
                    }
                    pos[s] += 1;
                }
            }
            if let Some(e) = winner.filter(|e| *e != Entry::Tomb) {
                out.push((k, e));
            }
        }
        out
    }

    pub fn table_bytes(&self) -> u64 {
        self.l0.iter().chain(self.levels.iter()).map(run_bytes).sum()
    }
}
