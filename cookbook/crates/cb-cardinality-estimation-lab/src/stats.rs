//! The statistics the estimators share: exact per-column marginals (the best possible single-column statistics), the
//! larger ndv of each join edge, and per edge the index from a parent key to its child rows (the one wander join walks).

use std::collections::BTreeMap;

use crate::query::{Pred, Query};
use crate::schema::{Db, EDGES, NT};

pub(crate) const BKT: usize = 64; // buckets of the aligned-bucket join histogram

pub(crate) struct Stats {
    rows: Vec<f64>,
    freq: Vec<Vec<BTreeMap<i64, u64>>>, // exact per-column marginals: the best possible single-column statistics
    pub(crate) edge_ndv: Vec<f64>,      // max(ndv(fk), ndv(pk)) per edge
    pub(crate) children: Vec<Vec<Vec<u32>>>, // per edge: parent key -> child rows (the index wander join walks)
}

pub(crate) fn build_stats(db: &Db) -> Stats {
    let rows = (0..NT).map(|t| db.rows(t) as f64).collect();
    let freq = (0..NT)
        .map(|t| {
            db.t[t]
                .iter()
                .map(|col| {
                    let mut m = BTreeMap::new();
                    col.iter().for_each(|&v| *m.entry(v).or_default() += 1);
                    m
                })
                .collect()
        })
        .collect::<Vec<Vec<BTreeMap<i64, u64>>>>();
    let (mut edge_ndv, mut children) = (vec![], vec![]);
    for &(ct, cc, pt, pc) in &EDGES {
        edge_ndv.push(freq[ct][cc].len().max(freq[pt][pc].len()) as f64);
        let mut idx = vec![vec![]; db.rows(pt)];
        for (r, &k) in db.t[ct][cc].iter().enumerate() {
            idx[k as usize].push(r as u32);
        }
        children.push(idx);
    }
    Stats {
        rows,
        freq,
        edge_ndv,
        children,
    }
}

impl Stats {
    pub(crate) fn sel(&self, p: &Pred) -> f64 {
        let hit: u64 = self.freq[p.t][p.c]
            .range(p.lo..=p.hi)
            .map(|(_, &c)| c)
            .sum();
        hit as f64 / self.rows[p.t]
    }
    /// Filtered cardinality of table t assuming its predicates are independent.
    pub(crate) fn base(&self, q: &Query, t: usize) -> f64 {
        q.preds
            .iter()
            .filter(|p| p.t == t)
            .fold(self.rows[t], |acc, p| acc * self.sel(p))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::schema::{TITLE, gen_db};

    #[test]
    fn marginals_are_exact() {
        let db = gen_db(2);
        let s = build_stats(&db);
        let all = Pred {
            t: TITLE,
            c: 2,
            lo: i64::MIN,
            hi: i64::MAX,
        };
        assert_eq!(s.sel(&all), 1.0);
        let none = Pred {
            t: TITLE,
            c: 2,
            lo: 0,
            hi: 0,
        };
        assert_eq!(s.sel(&none), 0.0, "no title is from year 0");
    }

    #[test]
    fn the_join_index_holds_every_child_row_once() {
        let db = gen_db(2);
        let s = build_stats(&db);
        for (e, &(child, ..)) in EDGES.iter().enumerate() {
            let n: usize = s.children[e].iter().map(Vec::len).sum();
            assert_eq!(n, db.rows(child));
        }
    }
}
