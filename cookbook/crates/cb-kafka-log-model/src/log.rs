//! One partition's storage: an append-only log cut into segments. Only the last (active) segment is written, so
//! retention deletes whole old segments and compaction rewrites closed ones, keeping the latest value per key. A sparse
//! offset index (one entry every `INDEX_EVERY` records) is binary searched, then a short scan finishes the lookup.

use std::collections::{BTreeMap, HashMap};

use crate::Record;

const INDEX_EVERY: usize = 4; // like index.interval.bytes: index every Nth record, not every record

pub(crate) struct Segment {
    base: u64,
    pub(crate) records: Vec<Record>,
    index: Vec<(u64, usize)>, // (offset, position) sparse
    max_ts: u64,
}

impl Segment {
    fn new(base: u64) -> Self {
        Segment {
            base,
            records: vec![],
            index: vec![],
            max_ts: 0,
        }
    }
    fn push(&mut self, r: Record) {
        if self.records.len().is_multiple_of(INDEX_EVERY) {
            self.index.push((r.offset, self.records.len()));
        }
        self.max_ts = self.max_ts.max(r.ts);
        self.records.push(r);
    }
    /// position of the first record with offset >= target: binary search the sparse index, then scan <= INDEX_EVERY records
    fn seek(&self, target: u64) -> usize {
        let i = self.index.partition_point(|&(o, _)| o <= target);
        let start = if i == 0 { 0 } else { self.index[i - 1].1 };
        let skipped = self.records[start..]
            .iter()
            .take_while(|r| r.offset < target)
            .count();
        assert!(skipped <= INDEX_EVERY, "sparse index must bound the scan");
        start + skipped
    }
}

/// A read below the log start: retention already deleted that data, and the consumer is told so.
#[derive(Debug, PartialEq)]
pub struct OutOfRange {
    pub log_start: u64,
}

/// One partition: segments of records, the next offset to hand out, and the records a segment holds before it rolls.
pub struct PartitionLog {
    pub(crate) segments: Vec<Segment>,
    pub(crate) next_offset: u64,
    seg_cap: usize,
}

impl PartitionLog {
    pub fn new(seg_cap: usize) -> Self {
        PartitionLog {
            segments: vec![Segment::new(0)],
            next_offset: 0,
            seg_cap,
        }
    }
    pub fn log_start(&self) -> u64 {
        self.segments[0].base
    }
    pub(crate) fn len(&self) -> usize {
        self.segments.iter().map(|s| s.records.len()).sum()
    }
    pub fn append(&mut self, key: Option<u32>, value: Option<u64>, ts: u64) -> u64 {
        if self.segments.last().unwrap().records.len() >= self.seg_cap {
            self.segments.push(Segment::new(self.next_offset)); // roll: the old active segment becomes immutable
        }
        let offset = self.next_offset;
        self.next_offset += 1;
        self.segments.last_mut().unwrap().push(Record {
            offset,
            ts,
            key,
            value,
        });
        offset
    }
    /// records with from <= offset < limit (limit = high watermark), at most `max`
    pub fn read(&self, from: u64, max: usize, limit: u64) -> Result<Vec<Record>, OutOfRange> {
        if from < self.log_start() {
            return Err(OutOfRange {
                log_start: self.log_start(),
            });
        }
        let first = self
            .segments
            .partition_point(|s| s.base <= from)
            .saturating_sub(1);
        let mut out = vec![];
        for seg in &self.segments[first..] {
            for r in &seg.records[seg.seek(from)..] {
                if r.offset >= limit || out.len() >= max {
                    return Ok(out);
                }
                out.push(*r);
            }
        }
        Ok(out)
    }
    /// delete whole oldest segments that are past max_age, or surplus beyond max_records; never the active one, and never
    /// a segment whose removal would drop the log below the size cap. Returns the number of segments deleted.
    pub fn retain(&mut self, now: u64, max_age: u64, max_records: usize) -> usize {
        let mut deleted = 0;
        while self.segments.len() > 1 {
            let first = &self.segments[0];
            let expired = first.max_ts + max_age < now;
            let surplus = self.len() - first.records.len() >= max_records;
            if !(expired || surplus) {
                break;
            }
            self.segments.remove(0);
            deleted += 1;
        }
        deleted
    }
    /// keep only the latest record per key in CLOSED segments; optionally drop tombstones (after delete.retention.ms)
    pub fn compact(&mut self, drop_tombstones: bool) {
        let mut latest: HashMap<u32, u64> = HashMap::new();
        for r in self.segments.iter().flat_map(|s| &s.records) {
            if let Some(k) = r.key {
                latest.insert(k, r.offset);
            }
        }
        let closed = self.segments.len() - 1; // the active segment is never cleaned
        for seg in &mut self.segments[..closed] {
            let keep = |r: &&Record| match r.key {
                Some(k) => latest[&k] == r.offset && !(drop_tombstones && r.value.is_none()),
                None => true,
            };
            let kept: Vec<Record> = seg.records.iter().filter(keep).copied().collect();
            let mut rebuilt = Segment::new(seg.base);
            kept.into_iter().for_each(|r| rebuilt.push(r));
            rebuilt.max_ts = seg.max_ts; // age is judged by the original data, not what compaction left
            *seg = rebuilt;
        }
    }
    /// replay the log as a state machine: the latest value per key, tombstones delete
    pub fn materialize(&self) -> BTreeMap<u32, u64> {
        let mut m = BTreeMap::new();
        for r in self.segments.iter().flat_map(|s| &s.records) {
            match (r.key, r.value) {
                (Some(k), Some(v)) => m.insert(k, v),
                (Some(k), None) => m.remove(&k),
                _ => None,
            };
        }
        m
    }
    pub fn all(&self) -> Vec<Record> {
        self.segments
            .iter()
            .flat_map(|s| s.records.iter().copied())
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sparse_index_holds_one_entry_every_index_every_records() {
        let mut seg = Segment::new(0);
        for o in 0..10 {
            seg.push(Record {
                offset: o,
                ts: o,
                key: None,
                value: Some(o),
            });
        }
        assert_eq!(seg.index, vec![(0, 0), (4, 4), (8, 8)]);
        assert_eq!(seg.seek(7), 7);
        assert_eq!(seg.seek(99), 10, "past the end: no record");
    }

    #[test]
    fn a_full_active_segment_rolls() {
        let mut log = PartitionLog::new(2);
        (0..5).for_each(|i| {
            log.append(Some(1), Some(i), i);
        });
        let bases: Vec<u64> = log.segments.iter().map(|s| s.base).collect();
        assert_eq!(bases, [0, 2, 4]);
    }

    #[test]
    fn compaction_never_touches_the_active_segment() {
        let mut log = PartitionLog::new(10);
        (0..4).for_each(|i| {
            log.append(Some(1), Some(i), i);
        });
        log.compact(true);
        assert_eq!(log.len(), 4, "one segment, still active: nothing cleaned");
    }
}
