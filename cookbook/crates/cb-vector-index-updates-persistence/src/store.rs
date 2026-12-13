//! The store: a memtable searched by brute force, a list of immutable segments, the `loc` map that says where each
//! id's one live copy is, and the operations on top: put, delete, flush, compaction in two phases, search and crash
//! recovery.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::sync::atomic::Ordering::Relaxed;

use crate::disk::{Disk, WalOp, decode_manifest, encode_manifest, encode_wal, replay_wal};
use crate::format::FormatError;
use crate::graph::Graph;
use crate::segment::{Cfg, Segment};
use crate::util::{l2, sort_pairs};

#[derive(Clone, Copy, PartialEq, Debug)]
enum Loc {
    Mem,
    Seg(u64),
}

/// An injected crash: the operation stopped half way, as if the process died.
#[derive(Debug)]
pub(crate) struct Crash;
/// Where to inject the next crash.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Fail {
    /// Segment file written, manifest NOT swapped (applies to flush and compaction).
    AfterFileBeforeManifest,
}
/// The LSM-style vector store.
pub(crate) struct Store {
    cfg: Cfg,
    pub(crate) disk: Disk,
    mem: Vec<(u64, Vec<f32>)>,
    mem_ix: HashMap<u64, usize>,
    pub(crate) segs: Vec<Arc<Segment>>,
    loc: HashMap<u64, Loc>,
    next_gen: u64,
    wal_start: usize,
    pub(crate) fail: Option<Fail>,
    pub(crate) stats: Stats,
}

/// Counters the checks print.
#[derive(Default, Clone, Debug)]
pub(crate) struct Stats {
    flushes: usize,
    pub(crate) compactions: usize,
    pub(crate) vectors_rewritten: usize,
    pub(crate) wal_replayed: usize,
    orphans_deleted: usize,
}
/// The output of compaction's first phase: the merged segment, built off the lock, and the generations it replaces.
pub(crate) struct Prepared {
    merged: Vec<u64>,
    seg: Arc<Segment>,
    bytes: Vec<u8>,
}

impl Store {
    pub(crate) fn open_empty(cfg: Cfg) -> Store {
        Store {
            cfg,
            disk: Disk::default(),
            mem: vec![],
            mem_ix: HashMap::new(),
            segs: vec![],
            loc: HashMap::new(),
            next_gen: 1,
            wal_start: 0,
            fail: None,
            stats: Stats::default(),
        }
    }
    /// Crash recovery: manifest -> segment files (checksummed) -> dead lists -> orphan GC -> WAL replay + truncate torn tail.
    pub(crate) fn recover(disk: Disk, cfg: Cfg) -> Result<Store, FormatError> {
        let mut s = Store::open_empty(cfg);
        s.next_gen = disk.files.keys().max().map_or(1, |g| g + 1); // above every file ever written, orphans included
        s.disk = disk;
        let mut keep = HashSet::new();
        if !s.disk.manifest.is_empty() {
            let (wal_start, segs) = decode_manifest(&s.disk.manifest)?;
            s.wal_start = wal_start;
            for (gid, dead_ids) in segs {
                let bytes = s
                    .disk
                    .files
                    .get(&gid)
                    .ok_or(FormatError::Corrupt("manifest names a missing file"))?;
                let seg = Segment::from_graph(gid, Graph::from_bytes(bytes)?);
                for id in dead_ids {
                    if let Some(&slot) = seg.slot_of.get(&id) {
                        seg.dead[slot as usize].store(true, Relaxed);
                    }
                }
                for (&id, &slot) in &seg.slot_of {
                    if !seg.is_dead(slot) {
                        s.loc.insert(id, Loc::Seg(gid));
                    }
                }
                keep.insert(gid);
                s.segs.push(Arc::new(seg));
            }
        }
        let before = s.disk.files.len();
        s.disk.files.retain(|g, _| keep.contains(g)); // orphans from a crash between "file written" and "manifest swapped"
        s.stats.orphans_deleted = before - s.disk.files.len();
        let (ops, valid_end) = replay_wal(&s.disk.wal, s.wal_start, s.cfg.dim);
        s.disk.wal.truncate(valid_end); // drop the torn tail so new appends are not hidden behind garbage
        s.stats.wal_replayed = ops.len();
        for op in ops {
            match op {
                WalOp::Put(id, v) => s.apply_put(id, v),
                WalOp::Del(id) => {
                    s.apply_delete(id);
                }
            }
        }
        Ok(s)
    }
    fn seg_by_gen(&self, gid: u64) -> Option<&Arc<Segment>> {
        self.segs.iter().find(|s| s.gid == gid)
    }
    fn apply_delete(&mut self, id: u64) -> bool {
        match self.loc.remove(&id) {
            None => false,
            Some(Loc::Mem) => {
                let i = self.mem_ix.remove(&id).unwrap();
                self.mem.swap_remove(i);
                if i < self.mem.len() {
                    self.mem_ix.insert(self.mem[i].0, i);
                }
                true
            }
            Some(Loc::Seg(g)) => {
                let seg = self.seg_by_gen(g).expect("loc points at a live segment");
                seg.dead[seg.slot_of[&id] as usize].store(true, Relaxed);
                true
            }
        }
    }
    fn apply_put(&mut self, id: u64, v: Vec<f32>) {
        self.apply_delete(id); // UPDATE = DELETE + INSERT
        self.mem_ix.insert(id, self.mem.len());
        self.mem.push((id, v));
        self.loc.insert(id, Loc::Mem);
    }
    pub(crate) fn put(&mut self, id: u64, v: &[f32]) -> Result<(), Crash> {
        assert_eq!(v.len(), self.cfg.dim);
        self.disk.wal.extend(encode_wal(1, id, Some(v))); // durable BEFORE it is applied; returning Ok is the acknowledgement
        self.apply_put(id, v.to_vec());
        if self.mem.len() >= self.cfg.flush_at {
            self.flush()?;
        }
        Ok(())
    }
    pub(crate) fn delete(&mut self, id: u64) -> bool {
        if !self.loc.contains_key(&id) {
            return false;
        }
        self.disk.wal.extend(encode_wal(2, id, None));
        self.apply_delete(id)
    }
    fn write_manifest(&mut self) {
        self.disk.manifest = encode_manifest(self.wal_start, &self.segs);
    }
    pub(crate) fn flush(&mut self) -> Result<(), Crash> {
        if self.mem.is_empty() {
            return Ok(());
        }
        let mut items = self.mem.clone();
        items.sort_by_key(|x| x.0); // deterministic build order
        let gid = self.next_gen;
        self.next_gen += 1;
        let seg = Arc::new(Segment::build(gid, self.cfg.dim, &items, &self.cfg));
        self.disk.files.insert(gid, seg.graph.to_bytes());
        if self.fail.take() == Some(Fail::AfterFileBeforeManifest) {
            return Err(Crash);
        }
        for (id, _) in &items {
            self.loc.insert(*id, Loc::Seg(gid));
        }
        self.segs.push(seg);
        self.mem.clear();
        self.mem_ix.clear();
        self.wal_start = self.disk.wal.len(); // everything before this offset is now durable inside segments or dead lists
        self.write_manifest();
        self.stats.flushes += 1;
        Ok(())
    }
    /// Phase 1 (read-only, no lock needed beyond a snapshot): merge live vectors of all segments into one rebuilt graph.
    pub(crate) fn compact_prepare(&self) -> Option<Prepared> {
        if self.segs.len() < 2 && self.segs.iter().all(|s| s.live_count() == s.graph.n()) {
            return None; // nothing to merge and nothing dead
        }
        let mut items: Vec<(u64, Vec<f32>)> = vec![];
        for s in &self.segs {
            for slot in 0..s.graph.n() as u32 {
                if !s.is_dead(slot) {
                    items.push((s.graph.ids[slot as usize], s.graph.vec(slot).to_vec()));
                }
            }
        }
        items.sort_by_key(|x| x.0);
        let gid = self.next_gen + self.segs.len() as u64 + 1000; // generation reserved without &mut; commit renumbers
        let seg = Arc::new(Segment::build(gid, self.cfg.dim, &items, &self.cfg));
        let bytes = seg.graph.to_bytes();
        Some(Prepared {
            merged: self.segs.iter().map(|s| s.gid).collect(),
            seg,
            bytes,
        })
    }
    /// Phase 2 (short, under the write lock): swap, re-marking anything deleted or updated since `prepare`.
    pub(crate) fn compact_commit(&mut self, p: Prepared) -> Result<(), Crash> {
        let gid = self.next_gen;
        self.next_gen += 1;
        let Prepared { merged, seg, bytes } = p;
        let graph = Graph::from_bytes(&bytes).expect("fresh bytes parse");
        let new = Segment::from_graph(gid, graph);
        self.disk.files.insert(gid, bytes);
        if self.fail.take() == Some(Fail::AfterFileBeforeManifest) {
            return Err(Crash);
        }
        let mut rewritten = 0;
        for (&id, &slot) in &new.slot_of {
            match self.loc.get(&id) {
                Some(Loc::Seg(g)) if merged.contains(g) => {
                    // still the live copy, unless the very same slot was killed after prepare: it was not (loc says live)
                    self.loc.insert(id, Loc::Seg(gid));
                    rewritten += 1;
                }
                _ => new.dead[slot as usize].store(true, Relaxed), // deleted, or updated into the memtable / a newer segment
            }
        }
        let old_gens: Vec<u64> = merged.clone();
        self.segs.retain(|s| !old_gens.contains(&s.gid));
        self.segs.insert(0, Arc::new(new));
        self.write_manifest(); // the commit point
        for g in old_gens {
            self.disk.files.remove(&g); // only after the manifest no longer names them
        }
        self.stats.compactions += 1;
        self.stats.vectors_rewritten += rewritten;
        let _ = seg;
        Ok(())
    }
    pub(crate) fn compact(&mut self) -> Result<(), Crash> {
        match self.compact_prepare() {
            Some(p) => self.compact_commit(p),
            None => Ok(()),
        }
    }
    /// Merge memtable (exact) and every segment; returns (nearest-first, distance computations).
    pub(crate) fn search(&self, q: &[f32], k: usize) -> (Vec<(f32, u64)>, u64) {
        let mut all: Vec<(f32, u64)> = self.mem.iter().map(|(id, v)| (l2(q, v), *id)).collect();
        let mut calls = self.mem.len() as u64;
        for s in &self.segs {
            let (r, c) = s.search(q, k, &self.cfg);
            all.extend(r);
            calls += c;
        }
        sort_pairs(&mut all);
        all.truncate(k);
        (all, calls)
    }
    pub(crate) fn live_len(&self) -> usize {
        self.loc.len()
    }
    pub(crate) fn get(&self, id: u64) -> Option<Vec<f32>> {
        match self.loc.get(&id)? {
            Loc::Mem => Some(self.mem[self.mem_ix[&id]].1.clone()),
            Loc::Seg(g) => {
                let s = self.seg_by_gen(*g)?;
                Some(s.graph.vec(s.slot_of[&id]).to_vec())
            }
        }
    }
    pub(crate) fn into_disk(self) -> Disk {
        self.disk
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cfg() -> Cfg {
        Cfg {
            dim: 2,
            m: 4,
            efc: 16,
            ef: 16,
            flush_at: 4,
            flat_threshold: 2,
        }
    }

    #[test]
    fn an_update_is_a_delete_plus_an_insert() {
        let mut s = Store::open_empty(cfg());
        for i in 0..4 {
            s.put(i, &[i as f32, 0.0]).unwrap(); // the fourth put flushes a segment
        }
        assert_eq!(s.segs.len(), 1);
        s.put(1, &[9.0, 9.0]).unwrap();
        assert_eq!(s.live_len(), 4, "one live copy per id");
        assert_eq!(s.get(1), Some(vec![9.0, 9.0]));
        assert_eq!(
            s.search(&[1.0, 0.0], 1).0[0].1,
            0,
            "the old copy of 1 is dead in its segment"
        );
    }

    #[test]
    fn recovery_drops_an_orphan_file_and_keeps_every_acknowledged_write() {
        let mut s = Store::open_empty(cfg());
        for i in 0..6 {
            s.put(i, &[i as f32, 1.0]).unwrap();
        }
        assert!(s.delete(2));
        s.fail = Some(Fail::AfterFileBeforeManifest);
        assert!(s.flush().is_err());
        let s = Store::recover(s.into_disk(), cfg()).unwrap();
        assert_eq!(s.stats.orphans_deleted, 1);
        assert_eq!(s.live_len(), 5);
        assert_eq!(s.get(2), None);
        assert_eq!(s.get(5), Some(vec![5.0, 1.0]));
    }
}
