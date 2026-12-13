//! Layer 4: a collection's memtable, its segments with their tombstones, where each id lives, and compaction in
//! three steps (plan under a read lock, build with no lock, commit under the write lock).

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use crate::bitmap::Bitmap;
use crate::config::Config;
use crate::schema::{Record, Schema};
use crate::segment::Segment;

// ============================================================ collection ============================================================
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Loc {
    Mem,
    Seg(u64, u32),
}
#[derive(Clone)]
pub(crate) struct SegHandle {
    pub(crate) seg: Arc<Segment>,
    pub(crate) dead: Bitmap,
}
impl SegHandle {
    pub(crate) fn live(&self) -> usize {
        self.seg.len() - self.dead.count()
    }
}
pub(crate) struct Collection {
    pub(crate) schema: Schema,
    pub(crate) mem: BTreeMap<u64, Record>,
    pub(crate) segments: Vec<SegHandle>,
    /// where the one live version of every id is
    pub(crate) loc: BTreeMap<u64, Loc>,
    pub(crate) next_sid: u64,
}
/// Inputs of one compaction, captured under the read lock.
pub(crate) struct CompactionPlan {
    pub(crate) collection: String,
    pub(crate) schema: Schema,
    pub(crate) inputs: Vec<SegHandle>,
}
pub(crate) struct CompactionJob {
    pub(crate) collection: String,
    input_sids: Vec<u64>,
    /// None when every input row is dead
    output: Option<Segment>,
}
impl Collection {
    pub(crate) fn new(schema: Schema) -> Collection {
        Collection {
            schema,
            mem: BTreeMap::new(),
            segments: vec![],
            loc: BTreeMap::new(),
            next_sid: 1,
        }
    }
    pub(crate) fn handle(&self, sid: u64) -> Option<&SegHandle> {
        self.segments.iter().find(|h| h.seg.sid == sid)
    }
    pub(crate) fn delete(&mut self, id: u64) -> bool {
        match self.loc.remove(&id) {
            None => false,
            Some(Loc::Mem) => self.mem.remove(&id).is_some(),
            Some(Loc::Seg(sid, row)) => {
                let h = self
                    .segments
                    .iter_mut()
                    .find(|h| h.seg.sid == sid)
                    .expect("loc points at a live segment");
                h.dead.set(row as usize);
                true
            }
        }
    }
    pub(crate) fn put(&mut self, id: u64, rec: Record) {
        self.delete(id);
        self.mem.insert(id, rec);
        self.loc.insert(id, Loc::Mem);
    }
    pub(crate) fn get(&self, id: u64) -> Option<Record> {
        match *self.loc.get(&id)? {
            Loc::Mem => self.mem.get(&id).cloned(),
            Loc::Seg(sid, row) => Some(self.handle(sid)?.seg.record(row as usize)),
        }
    }
    pub(crate) fn flush(&mut self, cfg: &Config) -> bool {
        if self.mem.is_empty() {
            return false;
        }
        let rows: Vec<(u64, Record)> = std::mem::take(&mut self.mem).into_iter().collect(); // BTreeMap: sorted by id
        let sid = self.next_sid;
        self.next_sid += 1;
        let seg = Arc::new(Segment::build(sid, &self.schema, rows, cfg));
        for (row, &id) in seg.ids.iter().enumerate() {
            self.loc.insert(id, Loc::Seg(sid, row as u32));
        }
        let dead = Bitmap::empty(seg.len());
        self.segments.push(SegHandle { seg, dead });
        true
    }
    /// Policy: rewrite segments with too many tombstones; if there are still too many segments, also merge the smallest.
    pub(crate) fn pick_compaction(&self, cfg: &Config, force: bool) -> Vec<SegHandle> {
        if force {
            let worth = self.segments.len() > 1 || self.segments.iter().any(|h| h.dead.count() > 0);
            return if worth { self.segments.clone() } else { vec![] };
        }
        let mut by_size: Vec<&SegHandle> = self.segments.iter().collect();
        by_size.sort_by_key(|h| (h.live(), h.seg.sid));
        let mut picked: BTreeSet<u64> = self
            .segments
            .iter()
            .filter(|h| h.dead.count() as f64 > cfg.max_dead_ratio * h.seg.len() as f64)
            .map(|h| h.seg.sid)
            .collect();
        if self.segments.len() > cfg.max_segments {
            // merging j segments into one removes j - 1
            let need = self.segments.len() - cfg.max_segments + 1;
            picked.extend(by_size.iter().take(need.max(2)).map(|h| h.seg.sid));
        }
        self.segments
            .iter()
            .filter(|h| picked.contains(&h.seg.sid))
            .cloned()
            .collect()
    }
    /// Swap the inputs for the output. Returns false (and changes nothing) if any input is gone.
    pub(crate) fn commit(&mut self, job: CompactionJob) -> bool {
        if !job.input_sids.iter().all(|&s| self.handle(s).is_some()) {
            return false;
        }
        if let Some(mut seg) = job.output {
            // the id reserved here is final; the graph seed used while building does not need to match it
            let sid = self.next_sid;
            self.next_sid += 1;
            seg.sid = sid;
            let mut dead = Bitmap::empty(seg.len());
            for (row, &id) in seg.ids.iter().enumerate() {
                match self.loc.get(&id) {
                    // still living in one of the inputs: nothing changed since the plan, so repoint
                    Some(&Loc::Seg(s, _)) if job.input_sids.contains(&s) => {
                        self.loc.insert(id, Loc::Seg(sid, row as u32));
                    }
                    // deleted, or updated into the memtable or a newer segment: the copy we built is stale
                    _ => dead.set(row),
                }
            }
            self.segments.push(SegHandle {
                seg: Arc::new(seg),
                dead,
            });
        }
        self.segments
            .retain(|h| !job.input_sids.contains(&h.seg.sid));
        true
    }
}
/// The slow step. It touches only immutable data and runs with NO lock held.
pub(crate) fn build_compaction(plan: CompactionPlan, cfg: &Config) -> CompactionJob {
    let mut rows: Vec<(u64, Record)> = vec![];
    for h in &plan.inputs {
        rows.extend(
            (0..h.seg.len())
                .filter(|&r| !h.dead.get(r))
                .map(|r| (h.seg.ids[r], h.seg.record(r))),
        );
    }
    rows.sort_by_key(|r| r.0);
    let input_sids: Vec<u64> = plan.inputs.iter().map(|h| h.seg.sid).collect();
    let seed = input_sids.iter().max().copied().unwrap_or(0) + 1;
    let output = (!rows.is_empty()).then(|| Segment::build(seed, &plan.schema, rows, cfg));
    CompactionJob {
        collection: plan.collection,
        input_sids,
        output,
    }
}
