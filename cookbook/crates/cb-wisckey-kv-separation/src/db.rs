//! The store: an LSM tree plus a value log, in one of two shapes depending on `threshold`.

use crate::lsm::{Config, Entry, Lsm};
use crate::vlog::{BLOCK, Key, Kind, OVERHEAD, ReadError, Vlog};

#[derive(Clone, Copy, Debug)]
pub struct Options {
    /// Values of this many bytes or more go to the value log and the tree holds a pointer. 0 separates everything (WiscKey); `usize::MAX`
    /// keeps every value in the tree (the baseline). Small values are still appended to the log, because the log is the write-ahead log.
    pub threshold: usize,
    pub lsm: Config,
}

#[derive(Debug, PartialEq, Eq)]
pub enum DbError {
    /// A pointer led to a record that is not the one it should be: the log and the tree disagree.
    Corrupt(&'static str),
    Read(ReadError),
}

#[derive(Clone, Copy, Debug, Default)]
pub struct IoStats {
    /// 4 KiB blocks of the value log read by point reads and scans.
    pub vlog_blocks_read: u64,
    pub gc_scanned: u64,
    pub gc_copied: u64,
    pub gc_freed: u64,
    pub replayed_bytes: u64,
}

pub struct Db {
    pub opts: Options,
    pub lsm: Lsm,
    pub vlog: Vlog,
    pub io: IoStats,
    /// Where the next garbage collection starts. It is stored with the tables, so it survives a crash.
    pub tail: u64,
}

/// What survives a crash: the tables, the log (its unsynced tail possibly cut), and the small metadata record.
pub struct Crashed {
    pub opts: Options,
    pub lsm: Lsm,
    pub vlog: Vlog,
    pub tail: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GcCrash {
    /// After the live records were copied to the head and synced, before the tree knows.
    AfterCopy,
    /// After the tree points at the copies, before the tail moved.
    AfterTree,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GcReport {
    pub scanned: u64,
    pub copied: u64,
    pub freed: u64,
}

/// A scan's result: the key and value pairs.
pub type Pairs = Vec<(Key, Vec<u8>)>;

pub enum ScanMode {
    /// Read each value as its pointer is met.
    Plain,
    /// Collect every pointer first, sort by offset, and read them in log order, merging neighbouring blocks into one request.
    Sorted,
}

impl Db {
    pub fn new(opts: Options) -> Db {
        Db { lsm: Lsm::new(opts.lsm), vlog: Vlog::default(), io: IoStats::default(), tail: 0, opts }
    }

    fn entry_for(&self, off: u64, value: &[u8]) -> Entry {
        if value.len() >= self.opts.threshold { Entry::Ptr { off, len: value.len() as u32 } } else { Entry::Inline(value.to_vec()) }
    }

    pub fn put(&mut self, key: Key, value: &[u8], sync: bool) {
        let off = self.vlog.append(key, Kind::Put, value);
        if sync {
            self.vlog.sync();
        }
        let e = self.entry_for(off, value);
        self.lsm.put(key, e);
        self.maybe_flush();
    }

    pub fn delete(&mut self, key: Key, sync: bool) {
        self.vlog.append(key, Kind::Delete, &[]);
        if sync {
            self.vlog.sync();
        }
        self.lsm.put(key, Entry::Tomb);
        self.maybe_flush();
    }

    fn maybe_flush(&mut self) {
        if self.lsm.full() {
            self.flush();
        }
    }

    /// Write the memtable out. The log is synced first: a table must never point at a record that could still be lost.
    pub fn flush(&mut self) {
        self.vlog.sync();
        self.lsm.flush(self.vlog.end());
    }

    fn read_value(&mut self, off: u64, key: Key, blocks: bool) -> Result<Vec<u8>, DbError> {
        let r = self.vlog.read(off).map_err(DbError::Read)?;
        if r.key != key || r.kind != Kind::Put {
            return Err(DbError::Corrupt("pointer leads to another record"));
        }
        if blocks {
            self.io.vlog_blocks_read += (r.next - 1) / BLOCK - off / BLOCK + 1;
        }
        Ok(r.value)
    }

    pub fn get(&mut self, key: Key) -> Result<Option<Vec<u8>>, DbError> {
        match self.lsm.get(key) {
            None | Some(Entry::Tomb) => Ok(None),
            Some(Entry::Inline(v)) => Ok(Some(v)),
            Some(Entry::Ptr { off, .. }) => self.read_value(off, key, true).map(Some),
        }
    }

    /// Up to `n` live pairs with key at least `start`. Returns the pairs and the number of read requests made to the value log.
    pub fn scan(&mut self, start: Key, n: usize, mode: ScanMode) -> Result<(Pairs, u64), DbError> {
        let entries = self.lsm.scan(start, n);
        let mut out = Vec::with_capacity(entries.len());
        let mut spans: Vec<(u64, u64)> = vec![]; // (first block, last block) of every pointer
        for (k, e) in entries {
            match e {
                Entry::Inline(v) => out.push((k, v)),
                Entry::Ptr { off, .. } => {
                    let v = self.read_value(off, k, false)?;
                    let end = off + (OVERHEAD + v.len()) as u64;
                    spans.push((off / BLOCK, (end - 1) / BLOCK));
                    out.push((k, v));
                }
                Entry::Tomb => unreachable!("scan hides tombstones"),
            }
        }
        // Count the requests: one per run of adjacent blocks, after sorting if asked, one per pointer otherwise.
        let requests = match mode {
            ScanMode::Plain => spans.len() as u64,
            ScanMode::Sorted => {
                spans.sort();
                let mut reqs = 0;
                let mut covered_to: Option<u64> = None;
                for (a, b) in spans {
                    match covered_to {
                        Some(c) if a <= c + 1 => covered_to = Some(c.max(b)),
                        _ => {
                            reqs += 1;
                            covered_to = Some(b);
                        }
                    }
                }
                reqs
            }
        };
        Ok((out, requests))
    }

    /// Reclaim about `bytes` of the log from its tail. A record is live if the tree still points at exactly this offset. Live records
    /// are copied to the head and the tree is updated; then, and only then, the tail moves. It never passes the point the tables cover:
    /// beyond that the log is the only copy of the memtable.
    pub fn gc_chunk(&mut self, bytes: u64, crash: Option<GcCrash>) -> Result<(GcReport, Option<Crashed>), DbError> {
        let limit = self.lsm.flushed_head;
        let start = self.tail.max(self.vlog.tail());
        let mut rep = GcReport::default();
        let mut off = start;
        let mut live: Vec<(Key, Vec<u8>)> = vec![];
        while off < limit && off - start < bytes {
            let r = self.vlog.read(off).map_err(DbError::Read)?;
            rep.scanned += r.next - off;
            let is_live = r.kind == Kind::Put && matches!(self.lsm.get(r.key), Some(Entry::Ptr { off: o, .. }) if o == off);
            if is_live {
                live.push((r.key, r.value));
            }
            off = r.next;
        }
        let mut copies = vec![];
        for (k, v) in &live {
            let new_off = self.vlog.append(*k, Kind::Put, v);
            rep.copied += (OVERHEAD + v.len()) as u64;
            copies.push((*k, new_off, v.len() as u32));
        }
        self.vlog.sync();
        if crash == Some(GcCrash::AfterCopy) {
            return Ok((rep, Some(self.crash_now(0))));
        }
        for (k, o, len) in copies {
            self.lsm.put(k, Entry::Ptr { off: o, len });
        }
        if crash == Some(GcCrash::AfterTree) {
            return Ok((rep, Some(self.crash_now(0))));
        }
        rep.freed = off - start;
        self.tail = off;
        self.vlog.discard_before(off);
        self.io.gc_scanned += rep.scanned;
        self.io.gc_copied += rep.copied;
        self.io.gc_freed += rep.freed;
        self.maybe_flush();
        Ok((rep, None))
    }

    fn crash_now(&mut self, keep_unsynced: u64) -> Crashed {
        let mut lsm = self.lsm.clone();
        lsm.mem.clear();
        lsm.mem_bytes = 0;
        let mut vlog = self.vlog.clone();
        vlog.crash(keep_unsynced);
        Crashed { opts: self.opts, lsm, vlog, tail: self.tail }
    }

    /// Power loss. The memtable is gone; the log keeps what was synced and `keep_unsynced` bytes beyond that, which may end mid-record.
    pub fn crash(mut self, keep_unsynced: u64) -> Crashed {
        self.crash_now(keep_unsynced)
    }

    /// Recovery: replay the log from the last flush point into a fresh memtable. The cost is the size of the memtable (the log
    /// written since the last flush), however big the database is. The first record that fails its checksum, or is cut short, ends
    /// the log: it and anything after it were never acknowledged.
    pub fn recover(c: Crashed) -> Db {
        let mut db = Db { lsm: c.lsm, vlog: c.vlog, io: IoStats::default(), tail: c.tail, opts: c.opts };
        let mut off = db.lsm.flushed_head.max(db.vlog.tail());
        let start = off;
        while let Ok(r) = db.vlog.read(off) {
            let e = match r.kind {
                Kind::Delete => Entry::Tomb,
                Kind::Put => db.entry_for(off, &r.value),
            };
            db.lsm.put(r.key, e);
            off = r.next;
        }
        db.io.replayed_bytes = off - start;
        db.vlog.truncate_to(off);
        db.vlog.sync();
        db
    }

    /// Bytes of value data the tree still points at (live values), as the log would hold them.
    pub fn live_log_bytes(&self) -> u64 {
        let all = self.lsm.scan(0, usize::MAX);
        all.iter().filter_map(|(_, e)| if let Entry::Ptr { len, .. } = e { Some(*len as u64 + OVERHEAD as u64) } else { None }).sum()
    }

    /// Everything written to storage so far: tables, and the log (including garbage-collection copies).
    pub fn bytes_written(&self) -> (u64, u64) {
        (self.lsm.stats.bytes_written, self.vlog.bytes_written)
    }
}
