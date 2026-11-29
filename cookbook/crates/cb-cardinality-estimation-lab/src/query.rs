//! Queries and their exact execution. A query is a connected set of tables joined along FK/PK edges, plus range and
//! equality filters. Its true cardinality comes from bottom-up weight propagation over the join tree.

use crate::schema::{Db, EDGES, NT};

#[derive(Clone, Debug)]
pub(crate) struct Pred {
    pub(crate) t: usize,
    pub(crate) c: usize,
    pub(crate) lo: i64,
    pub(crate) hi: i64,
}

#[derive(Clone, Debug)]
pub(crate) struct Query {
    pub(crate) mask: u32, // set of joined tables
    pub(crate) preds: Vec<Pred>,
}

impl Query {
    pub(crate) fn has(&self, t: usize) -> bool {
        self.mask >> t & 1 == 1
    }
    pub(crate) fn tables(&self) -> Vec<usize> {
        (0..NT).filter(|&t| self.has(t)).collect()
    }
    pub(crate) fn edges(&self) -> Vec<usize> {
        (0..EDGES.len())
            .filter(|&e| self.has(EDGES[e].0) && self.has(EDGES[e].2))
            .collect()
    }
    pub(crate) fn pred(&self, t: usize, c: usize) -> Option<&Pred> {
        self.preds.iter().find(|p| p.t == t && p.c == c)
    }
    /// The same predicates restricted to a subset of the tables (a sub-plan of the query).
    pub(crate) fn restrict(&self, mask: u32) -> Query {
        Query {
            mask,
            preds: self
                .preds
                .iter()
                .filter(|p| mask >> p.t & 1 == 1)
                .cloned()
                .collect(),
        }
    }
}

pub(crate) fn passes(db: &Db, q: &Query, t: usize, r: usize) -> bool {
    q.preds
        .iter()
        .filter(|p| p.t == t)
        .all(|p| (p.lo..=p.hi).contains(&db.t[t][p.c][r]))
}

/// The edges of the query touching table `t`, as (edge id, my column, other table, other column), excluding the way back to `from`.
pub(crate) fn incident(
    q: &Query,
    t: usize,
    from: Option<usize>,
) -> Vec<(usize, usize, usize, usize)> {
    q.edges()
        .into_iter()
        .filter_map(|e| {
            let (ct, cc, pt, pc) = EDGES[e];
            let (mine, o, oc) = if ct == t {
                (cc, pt, pc)
            } else if pt == t {
                (pc, ct, cc)
            } else {
                return None;
            };
            (Some(o) != from).then_some((e, mine, o, oc))
        })
        .collect()
}

/// Exact row weights of `t`: the number of join results of t's subtree that each surviving row participates in. The join graph of
/// every query is a tree, so a bottom-up pass multiplies per-key sums of the children into the parent rows.
fn weights(db: &Db, q: &Query, t: usize, from: Option<usize>) -> Vec<f64> {
    let mut w: Vec<f64> = (0..db.rows(t))
        .map(|r| passes(db, q, t, r) as u8 as f64)
        .collect();
    for (_, mine, o, oc) in incident(q, t, from) {
        let ow = weights(db, q, o, Some(t));
        let max_key = *db.t[o][oc].iter().max().unwrap() as usize;
        let mut sum = vec![0.0; max_key + 1];
        for (r, &x) in ow.iter().enumerate() {
            sum[db.t[o][oc][r] as usize] += x;
        }
        for r in 0..w.len() {
            if w[r] > 0.0 {
                w[r] *= sum.get(db.t[t][mine][r] as usize).copied().unwrap_or(0.0);
            }
        }
    }
    w
}

pub(crate) fn true_card(db: &Db, q: &Query) -> f64 {
    let root = q.tables()[0];
    weights(db, q, root, None).iter().sum()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::schema::{CAST, PERSON, TITLE, gen_db};

    #[test]
    fn an_unfiltered_fk_join_has_one_result_per_child_row() {
        let db = gen_db(1);
        let q = Query {
            mask: 1 << CAST | 1 << TITLE,
            preds: vec![],
        };
        assert_eq!(true_card(&db, &q), db.rows(CAST) as f64);
        let q3 = Query {
            mask: 1 << CAST | 1 << TITLE | 1 << PERSON,
            preds: vec![],
        };
        assert_eq!(
            true_card(&db, &q3),
            db.rows(CAST) as f64,
            "each cast row has one title and one person"
        );
    }

    #[test]
    fn a_filter_counts_exactly_the_rows_it_passes() {
        let db = gen_db(1);
        let p = Pred {
            t: TITLE,
            c: 1,
            lo: 0,
            hi: 0,
        };
        let want = (0..db.rows(TITLE))
            .filter(|&r| db.t[TITLE][1][r] == 0)
            .count();
        let q = Query {
            mask: 1 << TITLE,
            preds: vec![p],
        };
        assert_eq!(true_card(&db, &q), want as f64);
        assert_eq!(q.restrict(1 << TITLE).preds.len(), 1);
        assert!(
            q.restrict(1 << CAST).preds.is_empty(),
            "a sub-plan without title drops its filter"
        );
    }
}
