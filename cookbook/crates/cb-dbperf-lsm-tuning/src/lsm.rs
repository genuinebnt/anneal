//! The tree. Sorted runs are tables of blocks with an index and a Bloom filter. A compaction is a resumable job, so
//! it can run to the end at once (inline) or a few entries per put (incremental). Tables live in memory, or, with
//! `Lsm::on_disk`, in files (`disk`); the memtable and the value log are in memory either way.

use crate::bloom::Bloom;
use crate::disk::{TableFile, TableWriter};
use std::borrow::Cow;
use std::cmp::Reverse;
use std::collections::{BTreeMap, BinaryHeap};
use std::path::PathBuf;
use std::sync::Arc;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Val {
    Inline(Box<[u8]>),
    Ptr { off: u64, len: u32 },
}

#[derive(Clone, Debug)]
pub struct Entry {
    pub key: u64,
    pub val: Val,
}

fn esize(e: &Entry) -> usize {
    8 + match &e.val {
        Val::Inline(b) => b.len(),
        Val::Ptr { .. } => 12,
    }
}

enum Blocks {
    Memory(Vec<Vec<Entry>>),
    File(TableFile),
}

pub struct Table {
    id: u64,
    blocks: Blocks,
    first: Vec<u64>,
    sizes: Vec<u32>,
    bloom: Bloom,
    entries: usize,
    pub bytes: u64,
}

impl Table {
    pub fn index_bytes(&self) -> usize {
        self.first.len() * 8
    }
    pub fn bloom_bytes(&self) -> usize {
        self.bloom.bytes()
    }
    fn block_count(&self) -> usize {
        self.first.len()
    }
    /// Block `i`: borrowed from memory, or read from the table's file.
    fn block(&self, i: usize) -> Cow<'_, [Entry]> {
        match &self.blocks {
            Blocks::Memory(b) => Cow::Borrowed(&b[i]),
            Blocks::File(f) => Cow::Owned(f.read_block(i)),
        }
    }
}

struct Builder {
    block_size: usize,
    cur: Vec<Entry>,
    cur_bytes: usize,
    blocks: Vec<Vec<Entry>>,
    file: Option<TableWriter>,
    first: Vec<u64>,
    sizes: Vec<u32>,
    bloom: Bloom,
    entries: usize,
    bytes: u64,
}

impl Builder {
    fn new(block_size: usize, est_keys: usize, bpk: u32, file: Option<TableWriter>) -> Builder {
        Builder { block_size, cur: vec![], cur_bytes: 0, blocks: vec![], file, first: vec![], sizes: vec![], bloom: Bloom::new(est_keys, bpk), entries: 0, bytes: 0 }
    }
    fn end_block(&mut self) {
        self.sizes.push(self.cur_bytes as u32);
        self.cur_bytes = 0;
        let block = std::mem::take(&mut self.cur);
        match &mut self.file {
            Some(w) => w.push_block(&block),
            None => self.blocks.push(block),
        }
    }
    fn push(&mut self, e: Entry) {
        let s = esize(&e);
        if self.cur_bytes + s > self.block_size && !self.cur.is_empty() {
            self.end_block();
        }
        if self.cur.is_empty() {
            self.first.push(e.key);
        }
        self.bloom.insert(e.key);
        self.entries += 1;
        self.cur_bytes += s;
        self.bytes += s as u64;
        self.cur.push(e);
    }
    fn finish(mut self, id: u64) -> Table {
        if !self.cur.is_empty() {
            self.end_block();
        }
        let blocks = match self.file {
            Some(w) => Blocks::File(w.finish()),
            None => Blocks::Memory(self.blocks),
        };
        Table { id, blocks, first: self.first, sizes: self.sizes, bloom: self.bloom, entries: self.entries, bytes: self.bytes }
    }
}

#[derive(Clone)]
enum Source {
    Imm(Arc<Vec<Entry>>),
    Table(Arc<Table>),
}

impl Source {
    fn est_keys(&self) -> usize {
        match self {
            Source::Imm(v) => v.len(),
            Source::Table(t) => t.entries,
        }
    }
}

struct Cursor {
    src: Source,
    block: usize,
    i: usize,
    /// The current block of a table on disk, read once. Unused for blocks already in memory.
    loaded: Vec<Entry>,
}

impl Cursor {
    fn new(src: Source) -> Cursor {
        let mut c = Cursor { src, block: 0, i: 0, loaded: vec![] };
        c.load();
        c
    }
    fn load(&mut self) {
        if let Source::Table(t) = &self.src {
            if let Blocks::File(f) = &t.blocks {
                self.loaded = if self.block < f.blocks() { f.read_block(self.block) } else { vec![] };
            }
        }
    }
    fn current(&self) -> &[Entry] {
        match &self.src {
            Source::Imm(v) => v,
            Source::Table(t) => match &t.blocks {
                Blocks::Memory(b) => b.get(self.block).map_or(&[], |b| b),
                Blocks::File(_) => &self.loaded,
            },
        }
    }
    fn peek(&self) -> Option<&Entry> {
        self.current().get(self.i)
    }
    fn advance(&mut self) {
        self.i += 1;
        if let Source::Table(t) = &self.src {
            if self.block < t.block_count() && self.i >= self.current().len() {
                self.block += 1;
                self.i = 0;
                self.load();
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Policy {
    /// One run per level; a level merges into the next when it passes `T` times the one above.
    Leveled(usize),
    /// Up to `T` runs per level; a full level merges into one run of the next.
    Tiered(usize),
}

#[derive(Clone, Copy, Debug)]
pub struct Config {
    pub mem_bytes: usize,
    pub block_size: usize,
    pub bits_per_key: u32,
    pub policy: Policy,
    /// Values at least this long go to the value log; the tree keeps a 12-byte pointer.
    pub separate_at: Option<usize>,
    /// `Some(n)`: advance the running compaction by n entries per put. `None`: finish every compaction at once.
    pub slice: Option<usize>,
}

struct Job {
    cursors: Vec<Cursor>,
    heap: BinaryHeap<Reverse<(u64, usize)>>,
    out: Builder,
    dest: usize,
    remove: Vec<(usize, u64)>, // (level, table id)
    flush: bool,
}

#[derive(Default, Debug, Clone)]
pub struct Stats {
    pub user_bytes: u64,
    pub table_bytes_written: u64,
    pub vlog_bytes: u64,
    pub blocks_read: u64,
    pub bytes_read: u64,
    pub bloom_rejects: u64,
    pub bloom_false_pos: u64,
    pub vlog_reads: u64,
    pub stalls: u64,
}

pub struct Lsm {
    pub cfg: Config,
    mem: BTreeMap<u64, Val>,
    mem_bytes: usize,
    imm: Option<Arc<Vec<Entry>>>,
    levels: Vec<Vec<Arc<Table>>>, // each level newest first
    jobs: Option<Job>,
    vlog: Vec<u8>,
    next_id: u64,
    /// Where table files go; `None` keeps tables in memory.
    dir: Option<PathBuf>,
    pub stats: Stats,
}

impl Lsm {
    pub fn new(cfg: Config) -> Lsm {
        Lsm { cfg, mem: BTreeMap::new(), mem_bytes: 0, imm: None, levels: vec![], jobs: None, vlog: vec![], next_id: 1, dir: None, stats: Stats::default() }
    }

    /// The same tree with its tables as files in `dir`, which must exist and hold no `.sst` files. A table's file is
    /// removed when compaction replaces it, and all of them when the tree is dropped. Nothing is recovered from them: there
    /// is no manifest and no log.
    pub fn on_disk(cfg: Config, dir: impl Into<PathBuf>) -> Lsm {
        Lsm { dir: Some(dir.into()), ..Lsm::new(cfg) }
    }

    pub fn put(&mut self, k: u64, v: Vec<u8>) {
        self.stats.user_bytes += 8 + v.len() as u64;
        // a separated value goes to the log at once; the memtable holds only the pointer, so it counts physical bytes
        let val = match self.cfg.separate_at {
            Some(t) if v.len() >= t => {
                let off = self.vlog.len() as u64;
                self.stats.vlog_bytes += v.len() as u64;
                self.vlog.extend_from_slice(&v);
                Val::Ptr { off, len: v.len() as u32 }
            }
            _ => Val::Inline(v.into_boxed_slice()),
        };
        let e = Entry { key: k, val };
        self.mem_bytes += esize(&e);
        if let Some(old) = self.mem.insert(k, e.val) {
            self.mem_bytes -= esize(&Entry { key: k, val: old });
        }
        if self.mem_bytes >= self.cfg.mem_bytes {
            self.rotate();
        }
        if let Some(n) = self.cfg.slice {
            self.work(n);
        }
    }

    fn rotate(&mut self) {
        if self.imm.is_some() {
            // the flush has not finished: the writer must wait for it (a write stall)
            self.stats.stalls += 1;
            self.settle_until(|s| s.imm.is_none());
        }
        let mem = std::mem::take(&mut self.mem);
        self.mem_bytes = 0;
        let v: Vec<Entry> = mem.into_iter().map(|(key, val)| Entry { key, val }).collect();
        self.imm = Some(Arc::new(v));
        if self.cfg.slice.is_none() {
            self.settle_until(|_| false);
        }
    }

    fn settle_until(&mut self, done: impl Fn(&Lsm) -> bool) {
        loop {
            if done(self) {
                return;
            }
            if self.jobs.is_none() && !self.start_job() {
                return;
            }
            while self.jobs.is_some() {
                self.step(4096);
            }
        }
    }

    /// Run all pending flushes and compactions to the end.
    pub fn settle(&mut self) {
        self.settle_until(|_| false);
    }

    fn work(&mut self, n: usize) {
        if self.jobs.is_none() && !self.start_job() {
            return;
        }
        self.step(n);
    }

    fn level_bytes(&self, i: usize) -> u64 {
        self.levels[i].iter().map(|t| t.bytes).sum()
    }

    fn start_job(&mut self) -> bool {
        let mut inputs: Vec<Source> = vec![];
        let mut remove = vec![];
        let (dest, flush);
        if let Some(imm) = &self.imm {
            inputs.push(Source::Imm(imm.clone()));
            flush = true;
            match self.cfg.policy {
                Policy::Leveled(_) => {
                    dest = 0;
                    if let Some(l0) = self.levels.first().and_then(|l| l.first()) {
                        inputs.push(Source::Table(l0.clone()));
                        remove.push((0, l0.id));
                    }
                }
                Policy::Tiered(_) => dest = 0,
            }
        } else {
            flush = false;
            let mut found = None;
            for i in 0..self.levels.len() {
                let over = match self.cfg.policy {
                    Policy::Leveled(t) => self.level_bytes(i) > (self.cfg.mem_bytes as u64) * (t as u64).pow(i as u32 + 1),
                    Policy::Tiered(t) => self.levels[i].len() >= t,
                };
                if over {
                    found = Some(i);
                    break;
                }
            }
            let Some(i) = found else { return false };
            dest = i + 1;
            for t in &self.levels[i] {
                inputs.push(Source::Table(t.clone()));
                remove.push((i, t.id));
            }
            if let (Policy::Leveled(_), Some(next)) = (self.cfg.policy, self.levels.get(i + 1)) {
                for t in next {
                    inputs.push(Source::Table(t.clone()));
                    remove.push((i + 1, t.id));
                }
            }
        }
        let est: usize = inputs.iter().map(|s| s.est_keys()).sum();
        let cursors: Vec<Cursor> = inputs.into_iter().map(Cursor::new).collect();
        let mut heap = BinaryHeap::new();
        for (ci, c) in cursors.iter().enumerate() {
            if let Some(e) = c.peek() {
                heap.push(Reverse((e.key, ci)));
            }
        }
        let file = self.dir.as_ref().map(|d| TableWriter::create(d, self.next_id));
        let out = Builder::new(self.cfg.block_size, est, self.cfg.bits_per_key, file);
        self.jobs = Some(Job { cursors, heap, out, dest, remove, flush });
        true
    }

    /// Merge up to `n` input entries; install the result when the inputs are exhausted.
    fn step(&mut self, n: usize) {
        let job = self.jobs.as_mut().unwrap();
        let mut left = n;
        while left > 0 {
            let Some(Reverse((key, ci))) = job.heap.pop() else { break };
            // the lowest cursor index is the newest source: take its entry, skip older ones with the same key
            let e = job.cursors[ci].peek().unwrap().clone();
            job.cursors[ci].advance();
            if let Some(nx) = job.cursors[ci].peek() {
                job.heap.push(Reverse((nx.key, ci)));
            }
            while let Some(&Reverse((k2, c2))) = job.heap.peek() {
                if k2 != key {
                    break;
                }
                job.heap.pop();
                job.cursors[c2].advance();
                if let Some(nx) = job.cursors[c2].peek() {
                    job.heap.push(Reverse((nx.key, c2)));
                }
                left = left.saturating_sub(1);
            }
            job.out.push(e);
            left = left.saturating_sub(1);
        }
        if job.heap.is_empty() {
            self.install();
        }
    }

    fn install(&mut self) {
        let job = self.jobs.take().unwrap();
        let id = self.next_id;
        self.next_id += 1;
        let table = job.out.finish(id);
        self.stats.table_bytes_written += table.bytes;
        for (lv, tid) in &job.remove {
            self.levels[*lv].retain(|t| t.id != *tid);
        }
        while self.levels.len() <= job.dest {
            self.levels.push(vec![]);
        }
        if table.bytes > 0 {
            self.levels[job.dest].insert(0, Arc::new(table));
        }
        if job.flush {
            self.imm = None;
        }
    }

    fn read_val(&mut self, v: &Val) -> Vec<u8> {
        match v {
            Val::Inline(b) => b.to_vec(),
            Val::Ptr { off, len } => {
                self.stats.vlog_reads += 1;
                self.vlog[*off as usize..*off as usize + *len as usize].to_vec()
            }
        }
    }

    pub fn get(&mut self, k: u64) -> Option<Vec<u8>> {
        if let Some(v) = self.mem.get(&k).cloned() {
            return Some(self.read_val(&v));
        }
        if let Some(imm) = self.imm.clone() {
            if let Ok(i) = imm.binary_search_by_key(&k, |e| e.key) {
                return Some(self.read_val(&imm[i].val));
            }
        }
        for li in 0..self.levels.len() {
            for ti in 0..self.levels[li].len() {
                let t = self.levels[li][ti].clone();
                if !t.bloom.may_contain(k) {
                    self.stats.bloom_rejects += 1;
                    continue;
                }
                let b = t.first.partition_point(|&f| f <= k);
                if b == 0 {
                    self.stats.bloom_false_pos += 1;
                    continue;
                }
                let block = t.block(b - 1);
                self.stats.blocks_read += 1;
                self.stats.bytes_read += t.sizes[b - 1] as u64;
                match block.binary_search_by_key(&k, |e| e.key) {
                    Ok(i) => return Some(self.read_val(&block[i].val)),
                    Err(_) => self.stats.bloom_false_pos += 1,
                }
            }
        }
        None
    }

    pub fn runs(&self) -> Vec<usize> {
        self.levels.iter().map(|l| l.len()).collect()
    }

    pub fn table_bytes(&self) -> u64 {
        self.levels.iter().flatten().map(|t| t.bytes).sum()
    }

    pub fn filter_and_index_bytes(&self) -> (usize, usize) {
        let t = self.levels.iter().flatten();
        let (mut f, mut i) = (0, 0);
        for x in t {
            f += x.bloom_bytes();
            i += x.index_bytes();
        }
        (f, i)
    }
}
