//! Layers 6 and 7: search. Per segment the planner picks FLAT, PRE, POST or IN filtering, graph hits are rescored,
//! and a short graph result falls back to an exact scan. BM25 uses global statistics of the live rows.

use std::collections::BTreeMap;

use crate::bitmap::Bitmap;
use crate::collection::{Collection, SegHandle};
use crate::config::{Config, Metrics, bump};
use crate::error::{DbError, Result};
use crate::filter::Filter;
use crate::query::{Hit, Query, rrf};
use crate::schema::{FieldType, Record};
use crate::text::{bm25_idf, bm25_term, doc_tokens, tokenize};

impl Collection {
    /// Exact distances for the given rows of one segment.
    fn exact_rows(
        &self,
        h: &SegHandle,
        rows: impl Iterator<Item = usize>,
        q: &[f32],
        m: &Metrics,
    ) -> Vec<(f32, u64)> {
        let out: Vec<(f32, u64)> = rows
            .map(|r| {
                (
                    self.schema.metric.distance(q, h.seg.vector(r)),
                    h.seg.ids[r],
                )
            })
            .collect();
        bump(&m.distance_calls, out.len() as u64);
        out
    }
    fn search_segment(
        &self,
        h: &SegHandle,
        q: &[f32],
        query: &Query,
        k: usize,
        cfg: &Config,
        m: &Metrics,
    ) -> Vec<(f32, u64)> {
        let seg = &h.seg;
        let mut allowed = query
            .filter
            .as_ref()
            .map_or_else(|| Bitmap::full(seg.len()), |f| seg.eval(f));
        allowed.andnot_assign(&h.dead);
        let matches = allowed.count();
        if matches == 0 {
            return vec![];
        }
        let graph = match &seg.graph {
            Some(g) if !query.exact && matches > cfg.exact_scan_limit => g,
            other => {
                bump(
                    if other.is_none() {
                        &m.plan_flat
                    } else {
                        &m.plan_pre
                    },
                    1,
                );
                return self.exact_rows(h, allowed.iter(), q, m);
            }
        };
        let metric = self.schema.metric;
        let want = (k * cfg.oversample.max(1)).min(matches);
        let ef = query.ef.unwrap_or(cfg.ef_search).max(want);
        let selectivity = matches as f64 / seg.len() as f64;
        let score = |row: u32| seg.sq.distance(metric, q, row as usize);
        let mut calls = 0;
        let candidates: Vec<(f32, u32)> = if selectivity >= cfg.post_min_selectivity {
            bump(&m.plan_post, 1);
            // over-fetch by 1/selectivity so that about `ef` candidates survive the filter
            let wide = ((ef as f64 / selectivity).ceil() as usize).min(seg.len());
            graph
                .search(wide, &score, &|_| true, &mut calls)
                .into_iter()
                .filter(|c| allowed.get(c.1 as usize))
                .take(want)
                .collect()
        } else {
            bump(&m.plan_in, 1);
            graph
                .search(ef, &score, &|row| allowed.get(row as usize), &mut calls)
                .into_iter()
                .take(want)
                .collect()
        };
        bump(&m.distance_calls, calls);
        if candidates.len() < k.min(matches) {
            // never return a silently short answer
            bump(&m.plan_fallback, 1);
            return self.exact_rows(h, allowed.iter(), q, m);
        }
        // RESCORE: the SQ8 order is only a candidate generator
        self.exact_rows(h, candidates.into_iter().map(|c| c.1 as usize), q, m)
    }
    fn vector_search(
        &self,
        q: &[f32],
        query: &Query,
        k: usize,
        cfg: &Config,
        m: &Metrics,
    ) -> Vec<(f32, u64)> {
        let metric = self.schema.metric;
        let mut all: Vec<(f32, u64)> = self
            .mem
            .iter()
            .filter(|(_, r)| query.filter.as_ref().is_none_or(|f| f.matches(&r.meta)))
            .map(|(id, r)| (metric.distance(q, &r.vector), *id))
            .collect();
        bump(&m.distance_calls, all.len() as u64);
        for h in &self.segments {
            let mut part = self.search_segment(h, q, query, k, cfg, m);
            part.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
            part.truncate(k);
            all.extend(part);
        }
        all.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        all.truncate(k);
        if let Some(t) = query.max_distance {
            all.retain(|h| h.0 <= t);
        }
        all
    }
    /// BM25 over live rows with global statistics. The filter limits which rows are RETURNED, not the statistics.
    fn text_search(&self, text: &str, filter: Option<&Filter>, k: usize) -> Vec<(f64, u64)> {
        let mut terms = tokenize(text);
        terms.sort();
        terms.dedup();
        let mem_docs: Vec<(u64, &Record, Vec<String>)> = self
            .mem
            .iter()
            .map(|(id, r)| (*id, r, doc_tokens(&self.schema, &r.meta)))
            .collect();
        let n_docs = self.loc.len();
        let mut total_len: u64 = mem_docs.iter().map(|d| d.2.len() as u64).sum();
        for h in &self.segments {
            total_len += (0..h.seg.len())
                .filter(|&r| !h.dead.get(r))
                .map(|r| h.seg.doc_len[r] as u64)
                .sum::<u64>();
        }
        if total_len == 0 {
            return vec![];
        }
        let avg_len = total_len as f64 / n_docs as f64;
        let allowed: Vec<Bitmap> = self
            .segments
            .iter()
            .map(|h| filter.map_or_else(|| Bitmap::full(h.seg.len()), |f| h.seg.eval(f)))
            .collect();
        let mut scores: BTreeMap<u64, f64> = BTreeMap::new();
        for term in &terms {
            // (id, tf, len, passes filter) for every LIVE doc containing the term
            let mut found: Vec<(u64, f64, f64, bool)> = vec![];
            for (id, r, tokens) in &mem_docs {
                let tf = tokens.iter().filter(|t| *t == term).count();
                if tf > 0 {
                    found.push((
                        *id,
                        tf as f64,
                        tokens.len() as f64,
                        filter.is_none_or(|f| f.matches(&r.meta)),
                    ));
                }
            }
            for (h, ok) in self.segments.iter().zip(&allowed) {
                for &(row, tf) in h.seg.postings.get(term).map_or(&[][..], |v| v) {
                    if !h.dead.get(row as usize) {
                        found.push((
                            h.seg.ids[row as usize],
                            tf as f64,
                            h.seg.doc_len[row as usize] as f64,
                            ok.get(row as usize),
                        ));
                    }
                }
            }
            let idf = bm25_idf(n_docs, found.len());
            for (id, tf, len, ok) in found {
                if ok {
                    *scores.entry(id).or_default() += bm25_term(tf, len, avg_len, idf);
                }
            }
        }
        let mut out: Vec<(f64, u64)> = scores.into_iter().map(|(id, s)| (s, id)).collect();
        out.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
        out.truncate(k);
        out
    }
    pub(crate) fn query(&self, query: &Query, cfg: &Config, m: &Metrics) -> Result<Vec<Hit>> {
        bump(&m.queries, 1);
        if let Some(f) = &query.filter {
            f.type_check(&self.schema)?;
        }
        if query.text.is_some() && !self.schema.fields.values().any(|t| *t == FieldType::Text) {
            return Err(DbError::BadQuery(
                "this collection has no text field".into(),
            ));
        }
        let vector = query
            .vector
            .as_ref()
            .map(|v| self.schema.metric.prepare(v, self.schema.dim))
            .transpose()?;
        Ok(match (vector, &query.text) {
            (Some(v), None) => self
                .vector_search(&v, query, query.top_k, cfg, m)
                .into_iter()
                .map(|(d, id)| Hit {
                    id,
                    score: d as f64,
                })
                .collect(),
            (None, Some(t)) => self
                .text_search(t, query.filter.as_ref(), query.top_k)
                .into_iter()
                .map(|(s, id)| Hit { id, score: s })
                .collect(),
            (Some(v), Some(t)) => {
                let depth = (query.top_k * 4).max(50);
                let dense: Vec<u64> = self
                    .vector_search(&v, query, depth, cfg, m)
                    .into_iter()
                    .map(|p| p.1)
                    .collect();
                let lexical: Vec<u64> = self
                    .text_search(t, query.filter.as_ref(), depth)
                    .into_iter()
                    .map(|p| p.1)
                    .collect();
                rrf(&[dense, lexical], query.top_k)
            }
            (None, None) => return Err(DbError::BadQuery("empty query".into())),
        })
    }
    pub(crate) fn count(&self, filter: Option<&Filter>) -> Result<usize> {
        let Some(f) = filter else {
            return Ok(self.loc.len());
        };
        f.type_check(&self.schema)?;
        let in_segments: usize = self
            .segments
            .iter()
            .map(|h| {
                let mut b = h.seg.eval(f);
                b.andnot_assign(&h.dead);
                b.count()
            })
            .sum();
        Ok(in_segments + self.mem.values().filter(|r| f.matches(&r.meta)).count())
    }
}
