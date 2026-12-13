//! The query a search takes, built and checked by `QueryBuilder`; the hit it returns; and reciprocal rank fusion
//! for hybrid queries.

use std::collections::BTreeMap;

use crate::error::{DbError, Result};
use crate::filter::Filter;
use crate::filter_parser::Parser;

// ============================================================ queries ============================================================
#[derive(Clone, Debug, Default)]
pub(crate) struct Query {
    pub(crate) vector: Option<Vec<f32>>,
    pub(crate) text: Option<String>,
    pub(crate) top_k: usize,
    pub(crate) filter: Option<Filter>,
    /// keep only hits with distance <= this (vector queries)
    pub(crate) max_distance: Option<f32>,
    pub(crate) ef: Option<usize>,
    pub(crate) exact: bool,
}
/// Builder: collects errors from the filter string and reports the first one at `build`.
pub(crate) struct QueryBuilder {
    q: Query,
    error: Option<DbError>,
}
impl Query {
    pub(crate) fn builder() -> QueryBuilder {
        QueryBuilder {
            q: Query {
                top_k: 10,
                ..Query::default()
            },
            error: None,
        }
    }
}
const MAX_TOP_K: usize = 10_000;
impl QueryBuilder {
    pub(crate) fn vector(mut self, v: &[f32]) -> Self {
        self.q.vector = Some(v.to_vec());
        self
    }
    pub(crate) fn text(mut self, t: &str) -> Self {
        self.q.text = Some(t.to_string());
        self
    }
    pub(crate) fn top_k(mut self, k: usize) -> Self {
        self.q.top_k = k;
        self
    }
    pub(crate) fn filter(mut self, f: Filter) -> Self {
        self.q.filter = Some(f);
        self
    }
    pub(crate) fn filter_str(mut self, s: &str) -> Self {
        match Parser::parse(s) {
            Ok(f) => self.q.filter = Some(f),
            Err(e) => self.error = self.error.or(Some(e)),
        }
        self
    }
    pub(crate) fn max_distance(mut self, d: f32) -> Self {
        self.q.max_distance = Some(d);
        self
    }
    pub(crate) fn ef(mut self, ef: usize) -> Self {
        self.q.ef = Some(ef);
        self
    }
    pub(crate) fn exact(mut self, yes: bool) -> Self {
        self.q.exact = yes;
        self
    }
    pub(crate) fn build(self) -> Result<Query> {
        let bad = |m: &str| Err(DbError::BadQuery(m.into()));
        if let Some(e) = self.error {
            return Err(e);
        }
        let q = self.q;
        if q.vector.is_none() && q.text.is_none() {
            return bad("need a vector, a text, or both");
        }
        if q.top_k == 0 || q.top_k > MAX_TOP_K {
            return bad("top_k must be in 1..=10000");
        }
        if q.max_distance.is_some() && (q.text.is_some() || q.vector.is_none()) {
            return bad(
                "a distance threshold applies to pure vector queries only (rank-fusion scores are not distances)",
            );
        }
        if q.max_distance.is_some_and(|d| d.is_nan()) || q.ef.is_some_and(|e| e > 1_000_000) {
            return bad("threshold or ef out of range");
        }
        Ok(q)
    }
}
#[derive(Clone, PartialEq, Debug)]
pub(crate) struct Hit {
    pub(crate) id: u64,
    /// vector: distance (lower is better); text: BM25; hybrid: fused score (both higher is better)
    pub(crate) score: f64,
}

const RRF_C: f64 = 60.0;
pub(crate) fn rrf(lists: &[Vec<u64>], k: usize) -> Vec<Hit> {
    let mut score: BTreeMap<u64, f64> = BTreeMap::new();
    for list in lists {
        for (rank, id) in list.iter().enumerate() {
            *score.entry(*id).or_default() += 1.0 / (RRF_C + rank as f64 + 1.0);
        }
    }
    let mut out: Vec<Hit> = score
        .into_iter()
        .map(|(id, score)| Hit { id, score })
        .collect();
    out.sort_by(|a, b| b.score.total_cmp(&a.score).then(a.id.cmp(&b.id)));
    out.truncate(k);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_builder_refuses_queries_that_cannot_run() {
        assert!(
            Query::builder().top_k(3).build().is_err(),
            "no vector and no text"
        );
        assert!(Query::builder().vector(&[1.0]).top_k(0).build().is_err());
        assert!(
            Query::builder()
                .vector(&[1.0])
                .text("x")
                .max_distance(1.0)
                .build()
                .is_err()
        );
        assert!(
            Query::builder()
                .vector(&[1.0])
                .filter_str("year >")
                .build()
                .is_err()
        );
        assert!(
            Query::builder()
                .vector(&[1.0])
                .text("x")
                .top_k(5)
                .build()
                .is_ok()
        );
    }

    #[test]
    fn rank_fusion_rewards_ids_high_in_both_lists() {
        let fused = rrf(&[vec![1, 2, 3], vec![2, 3, 1]], 3);
        assert_eq!(fused[0].id, 2);
        assert!(fused.windows(2).all(|w| w[0].score >= w[1].score));
        assert_eq!(rrf(&[vec![9]], 5).len(), 1);
    }
}
