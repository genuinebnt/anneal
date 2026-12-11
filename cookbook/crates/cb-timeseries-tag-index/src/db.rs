//! A head index that takes writes, immutable compressed segments cut from it, and queries over both with time pruning.
use crate::index::{Index, Source, select_from};
use crate::labels::Labels;
use crate::matcher::{Matcher, Op};
use crate::postings::{Compressed, intersect_compressed};
use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet};

/// A frozen index: the same series and bounds, postings stored delta-varint compressed.
pub struct Segment {
    pub series: Vec<Labels>,
    pub bounds: Vec<(i64, i64)>,
    postings: BTreeMap<String, BTreeMap<String, Compressed>>,
    pub min_ts: i64,
    pub max_ts: i64,
}

impl Segment {
    pub fn freeze(ix: Index) -> Segment {
        let postings = ix
            .postings_map()
            .iter()
            .map(|(k, vals)| (k.clone(), vals.iter().map(|(v, p)| (v.clone(), Compressed::encode(p))).collect()))
            .collect();
        let min_ts = ix.bounds.iter().map(|b| b.0).min().unwrap_or(0);
        let max_ts = ix.bounds.iter().map(|b| b.1).max().unwrap_or(0);
        Segment { series: ix.series, bounds: ix.bounds, postings, min_ts, max_ts }
    }

    /// Query the frozen postings. When every matcher is a plain `=` on a non-empty value the lists are intersected while still
    /// compressed, seeking over skip blocks; anything else decodes the lists it needs.
    pub fn select(&self, ms: &[Matcher]) -> Vec<u32> {
        if !ms.is_empty() && ms.iter().all(|m| m.op == Op::Eq && !m.value.is_empty()) {
            let mut lists = Vec::new();
            for m in ms {
                match self.postings.get(&m.name).and_then(|v| v.get(&m.value)) {
                    Some(c) => lists.push(c),
                    None => return Vec::new(),
                }
            }
            return intersect_compressed(&lists);
        }
        select_from(self, ms)
    }

    pub fn encoded_bytes(&self) -> usize {
        self.postings.values().flat_map(|v| v.values()).map(|c| c.encoded_bytes()).sum()
    }

    pub fn raw_bytes(&self) -> usize {
        self.postings.values().flat_map(|v| v.values()).map(|c| c.len() * 4).sum()
    }

    pub fn label_values(&self, name: &str) -> Vec<&str> {
        self.postings.get(name).map_or(Vec::new(), |m| m.keys().map(|v| v.as_str()).collect())
    }
}

impl Source for Segment {
    fn n_series(&self) -> u32 {
        self.series.len() as u32
    }
    fn values(&self, name: &str) -> Vec<&str> {
        self.label_values(name)
    }
    fn postings(&self, name: &str, value: &str) -> Vec<u32> {
        self.postings.get(name).and_then(|m| m.get(value)).map(|c| c.decode()).unwrap_or_default()
    }
}

#[derive(Default)]
pub struct Db {
    pub head: Index,
    pub segments: Vec<Segment>,
    /// how many segment indexes queries have opened, to show that time pruning works
    pub opened: Cell<usize>,
}

impl Db {
    pub fn new() -> Db {
        Db::default()
    }

    /// Record a sample's series. (The sample's value would go to the storage engine; only identity and time matter to the index.)
    pub fn write(&mut self, labels: &Labels, ts: i64) -> u32 {
        self.head.add(labels, ts).0
    }

    /// Freeze the head into a segment. The next write starts a new head, so a series that is still active gets a new id there.
    pub fn cut(&mut self) {
        let head = std::mem::take(&mut self.head);
        if !head.series.is_empty() {
            self.segments.push(Segment::freeze(head));
        }
    }

    /// The label sets of series matching `ms` that have a sample in `[from, to]`, across the head and every segment that overlaps.
    pub fn select(&self, ms: &[Matcher], from: i64, to: i64) -> BTreeSet<Labels> {
        let mut out = BTreeSet::new();
        for id in self.head.select(ms) {
            let (lo, hi) = self.head.bounds[id as usize];
            if lo <= to && hi >= from {
                out.insert(self.head.series[id as usize].clone());
            }
        }
        for seg in &self.segments {
            if seg.min_ts > to || seg.max_ts < from {
                continue; // the whole segment is outside the range: its index is never opened
            }
            self.opened.set(self.opened.get() + 1);
            for id in seg.select(ms) {
                let (lo, hi) = seg.bounds[id as usize];
                if lo <= to && hi >= from {
                    out.insert(seg.series[id as usize].clone());
                }
            }
        }
        out
    }

    /// Retention: drop segments whose newest sample is older than `ts`. Returns how many went.
    pub fn drop_before(&mut self, ts: i64) -> usize {
        let n = self.segments.len();
        self.segments.retain(|s| s.max_ts >= ts);
        n - self.segments.len()
    }

    pub fn label_values(&self, name: &str) -> BTreeSet<String> {
        let mut out: BTreeSet<String> = self.head.label_values(name).into_iter().map(String::from).collect();
        for s in &self.segments {
            out.extend(s.label_values(name).into_iter().map(String::from));
        }
        out
    }

    /// Series entries held: the head's plus every segment's (a series that spans segments is counted in each).
    pub fn series_entries(&self) -> usize {
        self.head.series.len() + self.segments.iter().map(|s| s.series.len()).sum::<usize>()
    }
}
