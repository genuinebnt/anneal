//! The mutable index: series table, `label name -> value -> postings`, and `select`.
use crate::labels::Labels;
use crate::matcher::{Matcher, Op};
use crate::postings::{difference, intersect_many, union_many};
use std::collections::{BTreeMap, HashMap};

/// What `select` needs from an index, so the head and the compressed segments share one algorithm.
pub trait Source {
    fn n_series(&self) -> u32;
    /// The label values present for `name`.
    fn values(&self, name: &str) -> Vec<&str>;
    fn postings(&self, name: &str, value: &str) -> Vec<u32>;
}

/// Resolve matchers to series ids, following Prometheus' rules.
///
/// A series with no label `name` reads as `name=""`. So `status!="500"` matches series without a `status` label, and `status=""` selects
/// exactly those. A matcher that *accepts the empty string* cannot be answered from postings directly (the series it accepts without
/// the label appear in no list), so it is answered by its complement: find the series with a value it *rejects* and subtract them. A
/// matcher that rejects the empty string is answered by the union of the postings of the values it accepts, and these are intersected.
pub fn select_from<S: Source>(s: &S, ms: &[Matcher]) -> Vec<u32> {
    let mut positive: Vec<Vec<u32>> = Vec::new();
    let mut subtract: Vec<Vec<u32>> = Vec::new();
    for m in ms {
        if m.matches("") {
            // series whose value for this label exists and is rejected by `m`
            let rejected: Vec<Vec<u32>> = match m.op {
                Op::Ne => vec![s.postings(&m.name, &m.value)], // `!=` rejects exactly one value: a direct lookup
                _ => s.values(&m.name).into_iter().filter(|v| !m.matches(v)).map(|v| s.postings(&m.name, v)).collect(),
            };
            subtract.push(union_many(rejected));
        } else {
            let accepted: Vec<Vec<u32>> = match m.op {
                Op::Eq => vec![s.postings(&m.name, &m.value)],
                _ => s.values(&m.name).into_iter().filter(|v| m.matches(v)).map(|v| s.postings(&m.name, v)).collect(),
            };
            positive.push(union_many(accepted));
        }
    }
    let mut base = if positive.is_empty() { (0..s.n_series()).collect() } else { intersect_many(positive) };
    for sub in subtract {
        if base.is_empty() {
            break;
        }
        base = difference(&base, &sub);
    }
    base
}

#[derive(Default)]
pub struct Index {
    pub series: Vec<Labels>,
    pub bounds: Vec<(i64, i64)>,
    by_key: HashMap<String, u32>,
    postings: BTreeMap<String, BTreeMap<String, Vec<u32>>>,
}

#[derive(Debug, Default, Clone, PartialEq)]
pub struct IndexStats {
    pub series: usize,
    pub label_names: usize,
    pub label_pairs: usize,
    pub postings_entries: usize,
    pub longest_postings: usize,
}

impl Index {
    pub fn new() -> Index {
        Index::default()
    }

    /// The id of the series, creating it if it is new. Ids are handed out in increasing order, so appending to each postings list keeps
    /// it sorted without a search: that is why the head index is cheap to update.
    pub fn add(&mut self, labels: &Labels, ts: i64) -> (u32, bool) {
        if let Some(&id) = self.by_key.get(&labels.key()) {
            let b = &mut self.bounds[id as usize];
            b.0 = b.0.min(ts);
            b.1 = b.1.max(ts);
            return (id, false);
        }
        let id = self.series.len() as u32;
        self.series.push(labels.clone());
        self.bounds.push((ts, ts));
        self.by_key.insert(labels.key(), id);
        for (k, v) in labels.iter() {
            self.postings.entry(k.to_string()).or_default().entry(v.to_string()).or_default().push(id);
        }
        (id, true)
    }

    pub fn select(&self, ms: &[Matcher]) -> Vec<u32> {
        select_from(self, ms)
    }

    pub fn label_names(&self) -> Vec<&str> {
        self.postings.keys().map(|k| k.as_str()).collect()
    }

    pub fn label_values(&self, name: &str) -> Vec<&str> {
        self.postings.get(name).map_or(Vec::new(), |m| m.keys().map(|v| v.as_str()).collect())
    }

    pub fn stats(&self) -> IndexStats {
        let mut st = IndexStats { series: self.series.len(), label_names: self.postings.len(), ..IndexStats::default() };
        for vals in self.postings.values() {
            st.label_pairs += vals.len();
            for p in vals.values() {
                st.postings_entries += p.len();
                st.longest_postings = st.longest_postings.max(p.len());
            }
        }
        st
    }

    /// The raw postings, for freezing into a segment.
    pub fn postings_map(&self) -> &BTreeMap<String, BTreeMap<String, Vec<u32>>> {
        &self.postings
    }
}

impl Source for Index {
    fn n_series(&self) -> u32 {
        self.series.len() as u32
    }
    fn values(&self, name: &str) -> Vec<&str> {
        self.label_values(name)
    }
    fn postings(&self, name: &str, value: &str) -> Vec<u32> {
        self.postings.get(name).and_then(|m| m.get(value)).cloned().unwrap_or_default()
    }
}

/// The scan the index replaces, used as the test oracle: every series, every matcher.
pub fn scan(series: &[Labels], ms: &[Matcher]) -> Vec<u32> {
    series.iter().enumerate().filter(|(_, l)| ms.iter().all(|m| m.matches(l.get(&m.name)))).map(|(i, _)| i as u32).collect()
}
