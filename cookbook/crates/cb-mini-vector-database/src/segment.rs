//! Layer 3, the immutable segment: ids, vectors, metadata, SQ8 codes, a payload index from (field, value) to a
//! bitmap, BM25 postings and a graph unless the segment is small. Shared by `Arc`; only its tombstones change.

use std::collections::BTreeMap;
use std::ops::Bound;

use crate::bitmap::Bitmap;
use crate::config::Config;
use crate::filter::{CmpOp, Filter};
use crate::graph::Graph;
use crate::schema::{FieldType, Meta, Record, Schema, Value};
use crate::sq8::Sq8;
use crate::text::doc_tokens;

// ============================================================ immutable segment ============================================================

pub(crate) struct Segment {
    pub(crate) sid: u64,
    pub(crate) ids: Vec<u64>,
    /// full precision, "cold": read only for rescoring and exact scans
    vectors: Vec<f32>,
    metas: Vec<Meta>,
    pub(crate) sq: Sq8,
    pub(crate) graph: Option<Graph>,
    /// field -> value -> rows
    index: BTreeMap<String, BTreeMap<Value, Bitmap>>,
    /// term -> (row, term frequency), sorted by row
    pub(crate) postings: BTreeMap<String, Vec<(u32, u32)>>,
    pub(crate) doc_len: Vec<u32>,
}
impl Segment {
    /// `rows` must be sorted by id. A `graph` is supplied when loading a snapshot, so the graph is restored rather than rebuilt.
    pub(crate) fn assemble(
        sid: u64,
        schema: &Schema,
        rows: Vec<(u64, Record)>,
        graph: Option<Graph>,
    ) -> Segment {
        let n = rows.len();
        let (mut ids, mut vectors, mut metas) = (
            Vec::with_capacity(n),
            Vec::with_capacity(n * schema.dim),
            Vec::with_capacity(n),
        );
        for (id, r) in rows {
            ids.push(id);
            vectors.extend(r.vector);
            metas.push(r.meta);
        }
        let mut index: BTreeMap<String, BTreeMap<Value, Bitmap>> = BTreeMap::new();
        let mut postings: BTreeMap<String, Vec<(u32, u32)>> = BTreeMap::new();
        let mut doc_len = vec![0u32; n];
        for (row, meta) in metas.iter().enumerate() {
            for (field, v) in meta {
                if schema.fields[field] != FieldType::Text {
                    index
                        .entry(field.clone())
                        .or_default()
                        .entry(v.clone())
                        .or_insert_with(|| Bitmap::empty(n))
                        .set(row);
                }
            }
            let tokens = doc_tokens(schema, meta);
            doc_len[row] = tokens.len() as u32;
            let mut tf: BTreeMap<String, u32> = BTreeMap::new();
            tokens
                .into_iter()
                .for_each(|t| *tf.entry(t).or_default() += 1);
            for (t, c) in tf {
                postings.entry(t).or_default().push((row as u32, c));
            }
        }
        let sq = Sq8::build(&vectors, schema.dim);
        Segment {
            sid,
            ids,
            vectors,
            metas,
            sq,
            graph,
            index,
            postings,
            doc_len,
        }
    }
    pub(crate) fn build(
        sid: u64,
        schema: &Schema,
        rows: Vec<(u64, Record)>,
        cfg: &Config,
    ) -> Segment {
        let mut s = Segment::assemble(sid, schema, rows, None);
        if s.len() > cfg.flat_threshold {
            s.graph = Some(Graph::build(
                &s.vectors,
                schema.dim,
                schema.metric,
                cfg.m,
                cfg.ef_construction,
                sid,
            ));
        }
        s
    }
    pub(crate) fn len(&self) -> usize {
        self.ids.len()
    }
    pub(crate) fn vector(&self, row: usize) -> &[f32] {
        let dim = self.vectors.len() / self.len();
        &self.vectors[row * dim..(row + 1) * dim]
    }
    pub(crate) fn record(&self, row: usize) -> Record {
        Record {
            vector: self.vector(row).to_vec(),
            meta: self.metas[row].clone(),
        }
    }
    /// Evaluate a type-checked filter with the inverted index: the result must equal `Filter::matches` row by row.
    pub(crate) fn eval(&self, f: &Filter) -> Bitmap {
        let n = self.len();
        let union =
            |field: &str, lo: Bound<Value>, hi: Bound<Value>, keep: &dyn Fn(&Value) -> bool| {
                let mut out = Bitmap::empty(n);
                if let Some(values) = self.index.get(field) {
                    values
                        .range((lo, hi))
                        .filter(|(v, _)| keep(v))
                        .for_each(|(_, b)| out.or_assign(b));
                }
                out
            };
        match f {
            Filter::Cmp(name, op, v) => {
                use Bound::{Excluded, Included, Unbounded};
                let (lo, hi) = match op {
                    CmpOp::Eq => (Included(v.clone()), Included(v.clone())),
                    CmpOp::Ne => (Unbounded, Unbounded),
                    CmpOp::Lt => (Unbounded, Excluded(v.clone())),
                    CmpOp::Le => (Unbounded, Included(v.clone())),
                    CmpOp::Gt => (Excluded(v.clone()), Unbounded),
                    CmpOp::Ge => (Included(v.clone()), Unbounded),
                };
                union(name, lo, hi, &|x| *op != CmpOp::Ne || x != v)
            }
            Filter::In(name, set) => {
                let mut out = Bitmap::empty(n);
                for v in set {
                    if let Some(b) = self.index.get(name).and_then(|m| m.get(v)) {
                        out.or_assign(b);
                    }
                }
                out
            }
            Filter::Range(name, lo, hi) => {
                // BTreeMap::range panics when start > end, and an inverted range is a legal (empty) query
                if lo > hi {
                    Bitmap::empty(n)
                } else {
                    union(
                        name,
                        Bound::Included(Value::Int(*lo)),
                        Bound::Included(Value::Int(*hi)),
                        &|_| true,
                    )
                }
            }
            Filter::And(fs) => fs.iter().fold(Bitmap::full(n), |mut acc, f| {
                acc.and_assign(&self.eval(f));
                acc
            }),
            Filter::Or(fs) => fs.iter().fold(Bitmap::empty(n), |mut acc, f| {
                acc.or_assign(&self.eval(f));
                acc
            }),
            Filter::Not(f) => {
                let mut b = self.eval(f);
                b.not_assign();
                b
            }
        }
    }
}
