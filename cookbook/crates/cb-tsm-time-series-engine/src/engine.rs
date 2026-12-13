//! The engine's memory and its two hot paths. The write path validates a whole batch, appends ONE WAL record (the
//! acknowledgement point), then updates the index and the head. The read path selects series through the
//! postings, skips blocks by [mint, maxt] and merges blocks and head, newer data winning.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use crate::codec::STALE;
use crate::disk::{Block, Disk, EngineError, Failpoint, Record, Stats, encode_record};
use crate::matchers::{Labels, Matcher};
use crate::postings::{difference, intersect, union};
use crate::query::{Agg, downsample};

pub(crate) struct Engine {
    pub(crate) disk: Disk,
    max_series: usize,
    pub(crate) series: Vec<Labels>,
    by_labels: HashMap<Labels, u32>,
    postings: HashMap<(String, String), Vec<u32>>,
    values: BTreeMap<String, BTreeSet<String>>,
    pub(crate) head: BTreeMap<u32, BTreeMap<i64, u64>>,
    pub(crate) fail: Option<Failpoint>,
    pub(crate) stats: Stats,
}

impl Engine {
    pub(crate) fn new(max_series: usize) -> Engine {
        Self::from_parts(Disk::new(), max_series)
    }
    pub(crate) fn from_parts(disk: Disk, max_series: usize) -> Engine {
        Engine {
            disk,
            max_series,
            series: vec![],
            by_labels: HashMap::new(),
            postings: HashMap::new(),
            values: BTreeMap::new(),
            head: BTreeMap::new(),
            fail: None,
            stats: Stats::default(),
        }
    }
    pub(crate) fn register(&mut self, l: &Labels) -> u32 {
        let id = self.series.len() as u32;
        for (k, v) in l {
            self.postings
                .entry((k.clone(), v.clone()))
                .or_default()
                .push(id); // ids grow, so lists stay sorted
            self.values.entry(k.clone()).or_default().insert(v.clone());
        }
        self.by_labels.insert(l.clone(), id);
        self.series.push(l.clone());
        id
    }
    pub(crate) fn head_insert(&mut self, id: u32, t: i64, bits: u64) {
        let m = self.head.entry(id).or_default();
        if m.range(t + 1..).next().is_some() {
            self.stats.ooo_writes += 1;
        }
        m.insert(t, bits);
    }

    // ---- write path
    pub(crate) fn write(&mut self, batch: &[(Labels, i64, f64)]) -> Result<(), EngineError> {
        // 1. validate everything first so a rejected batch changes nothing (atomic batches)
        let mut fresh: Vec<Labels> = Vec::new();
        for (l, t, _) in batch {
            if *t < self.disk.floor {
                return Err(EngineError::TooOld {
                    ts: *t,
                    floor: self.disk.floor,
                });
            }
            if !self.by_labels.contains_key(l) && !fresh.contains(l) {
                fresh.push(l.clone());
            }
        }
        if self.series.len() + fresh.len() > self.max_series {
            return Err(EngineError::SeriesLimit {
                limit: self.max_series,
            });
        }
        if batch.is_empty() {
            return Ok(());
        }
        // 2. durable log record: new series defs + samples
        let new_series: Vec<(u32, Labels)> = fresh
            .iter()
            .enumerate()
            .map(|(i, l)| ((self.series.len() + i) as u32, l.clone()))
            .collect();
        let id_of = |l: &Labels| {
            new_series
                .iter()
                .find(|(_, x)| x == l)
                .map(|(i, _)| *i)
                .or_else(|| self.by_labels.get(l).copied())
                .unwrap()
        };
        let samples: Vec<(u32, i64, u64)> = batch
            .iter()
            .map(|(l, t, v)| (id_of(l), *t, v.to_bits()))
            .collect();
        let rec = encode_record(&Record::Write {
            series: new_series.clone(),
            samples: samples.clone(),
        });
        if let Some(Failpoint::TornWal(seed)) = self.fail.take() {
            let cut = (seed % rec.len() as u64) as usize; // strictly inside the record: never acknowledged
            self.disk.wal.extend_from_slice(&rec[..cut]);
            return Err(EngineError::Crashed);
        }
        self.disk.wal.extend_from_slice(&rec); // <- acknowledgement point (an fsync in a real engine)
        // 3. in-memory state
        for (_, l) in &new_series {
            self.register(l);
        }
        for (id, t, bits) in samples {
            self.head_insert(id, t, bits);
        }
        Ok(())
    }
    pub(crate) fn write_stale(&mut self, l: &Labels, t: i64) -> Result<(), EngineError> {
        self.write(&[(l.clone(), t, f64::from_bits(STALE))])
    }

    // ---- series selection
    fn all_ids(&self) -> Vec<u32> {
        (0..self.series.len() as u32).collect()
    }
    fn ids_for(&self, m: &Matcher) -> Vec<u32> {
        let empty = BTreeSet::new();
        let vals = self.values.get(&m.name).unwrap_or(&empty);
        let mut ids: Vec<u32> = vec![];
        let mut present: Vec<u32> = vec![];
        for v in vals {
            let list = &self.postings[&(m.name.clone(), v.clone())];
            if m.matches(v) {
                ids = union(&ids, list);
            }
            present = union(&present, list);
        }
        if m.matches("") {
            ids = union(&ids, &difference(&self.all_ids(), &present)); // series that lack the label
        }
        ids
    }
    pub(crate) fn select_ids(&self, ms: &[Matcher]) -> Vec<u32> {
        let mut acc: Option<Vec<u32>> = None;
        for m in ms {
            let ids = self.ids_for(m);
            acc = Some(match acc {
                None => ids,
                Some(a) => intersect(&a, &ids),
            });
        }
        acc.unwrap_or_else(|| self.all_ids())
    }

    // ---- read path
    pub(crate) fn query_raw(
        &mut self,
        ms: &[Matcher],
        mint: i64,
        maxt: i64,
    ) -> Vec<(Labels, Vec<(i64, u64)>)> {
        let lo = mint.max(self.disk.floor);
        let ids = self.select_ids(ms);
        let blocks: Vec<&Block> = self
            .disk
            .blocks
            .iter()
            .filter(|b| b.maxt >= lo && b.mint <= maxt)
            .collect();
        self.stats.blocks_total_seen += self.disk.blocks.len() as u64;
        self.stats.blocks_scanned += blocks.len() as u64;
        let mut out = vec![];
        for id in ids {
            let mut merged: BTreeMap<i64, u64> = BTreeMap::new();
            for b in &blocks {
                merged.extend(b.series_points(id)); // ascending block id: newer overwrites older
            }
            if let Some(h) = self.head.get(&id) {
                merged.extend(h.iter().map(|(&t, &v)| (t, v)));
            }
            let pts: Vec<(i64, u64)> = merged
                .into_iter()
                .filter(|&(t, _)| t >= lo && t <= maxt)
                .collect();
            if !pts.is_empty() {
                out.push((self.series[id as usize].clone(), pts));
            }
        }
        out.sort_by(|a, b| a.0.cmp(&b.0));
        out
    }
    pub(crate) fn query_range(
        &mut self,
        ms: &[Matcher],
        start: i64,
        end: i64,
        step: i64,
        agg: Agg,
    ) -> Vec<(Labels, Vec<(i64, f64)>)> {
        self.query_raw(ms, start, end - 1)
            .into_iter()
            .map(|(l, pts)| (l, downsample(&pts, start, end, step, agg)))
            .filter(|(_, v)| !v.is_empty())
            .collect()
    }

    pub(crate) fn cardinality_report(&self) -> Vec<(String, usize)> {
        let mut v: Vec<(String, usize)> = self
            .values
            .iter()
            .map(|(k, s)| (k.clone(), s.len()))
            .collect();
        v.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
        v
    }
    pub(crate) fn index_entries(&self) -> usize {
        self.postings.values().map(|p| p.len()).sum()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::matchers::{Op, labels};

    #[test]
    fn a_rejected_batch_changes_nothing() {
        let mut e = Engine::new(1);
        e.write(&[(labels("m", &[("k", "a")]), 1, 1.0)]).unwrap();
        let wal = e.disk.wal.len();
        let batch = [
            (labels("m", &[("k", "a")]), 2, 2.0),
            (labels("m", &[("k", "b")]), 2, 2.0),
        ];
        assert_eq!(e.write(&batch), Err(EngineError::SeriesLimit { limit: 1 }));
        assert_eq!(e.disk.wal.len(), wal, "no WAL bytes for a rejected batch");
        let all = [Matcher::new("__name__", Op::Eq, "m").unwrap()];
        assert_eq!(
            e.query_raw(&all, 0, 10)[0].1.len(),
            1,
            "the valid sample of the batch was not applied"
        );
    }

    #[test]
    fn same_timestamp_is_last_write_wins_and_late_samples_are_counted() {
        let mut e = Engine::new(usize::MAX);
        let l = labels("m", &[]);
        for (t, v) in [(10, 1.0), (10, 2.0), (5, 3.0)] {
            e.write(&[(l.clone(), t, v)]).unwrap();
        }
        let all = [Matcher::new("__name__", Op::Eq, "m").unwrap()];
        let pts = &e.query_raw(&all, 0, 20)[0].1;
        assert_eq!(pts, &[(5, 3.0f64.to_bits()), (10, 2.0f64.to_bits())]);
        assert_eq!(e.stats.ooo_writes, 1);
    }
}
