//! The cost-based optimizer and the executor. The optimizer picks an access path (sequential scan or an index) and a
//! hash-join build side from the CURRENT statistics, and honours hints when it can. The executor runs a plan to the
//! end and counts work units: row 1, index descent 2, index entry 4, hash build 1.5 per row, probe 1.

use std::collections::HashMap;

use crate::catalog::{Db, NT, NU, Stats, T, U};
use crate::query::{Hint, Pred, Query};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub(crate) enum Access {
    Seq,
    Idx(usize),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) struct Plan {
    pub(crate) access: Access,
    pub(crate) build: usize, // join queries: which side the hash table is built on
}

fn est_sel(st: &Stats, p: &Pred) -> f64 {
    let s = &st.sample[p.c];
    (s.partition_point(|&v| v <= p.hi) - s.partition_point(|&v| v < p.lo)) as f64 / s.len() as f64
}

pub(crate) fn candidates(db: &Db, q: &Query) -> Vec<Access> {
    let mut v = vec![Access::Seq];
    for p in &q.preds {
        if db.t[T].idx[p.c].is_some() && !v.contains(&Access::Idx(p.c)) {
            v.push(Access::Idx(p.c));
        }
    }
    v
}

/// Cost-based choice with the CURRENT statistics; returns the plan, its estimated cost and whether a hint could not be honoured.
pub(crate) fn optimise(db: &Db, q: &Query) -> (Plan, f64, bool) {
    let st = &db.stats[T];
    let rows_est: f64 = NT as f64 * q.preds.iter().map(|p| est_sel(st, p)).product::<f64>();
    let access_cost = |a: Access| match a {
        Access::Seq => NT as f64,
        Access::Idx(c) => {
            2.0 + 4.0
                * NT as f64
                * q.preds
                    .iter()
                    .filter(|p| p.c == c)
                    .map(|p| est_sel(st, p))
                    .product::<f64>()
        }
    };
    let mut ignored = false;
    let mut cands = candidates(db, q);
    for h in &q.hints {
        match h {
            Hint::Seq => cands = vec![Access::Seq],
            Hint::Index(c) if cands.contains(&Access::Idx(*c)) => cands = vec![Access::Idx(*c)],
            Hint::Index(_) => ignored = true, // hinted index missing or not applicable: fall back, never fail the query
            Hint::Build(_) => {}
        }
    }
    let access = *cands
        .iter()
        .min_by(|&&a, &&b| access_cost(a).partial_cmp(&access_cost(b)).unwrap())
        .unwrap();
    let hash = |build: usize| {
        if build == T {
            1.5 * rows_est + NU as f64
        } else {
            1.5 * NU as f64 + rows_est
        }
    };
    let mut build = if hash(T) <= hash(U) { T } else { U };
    if let Some(Hint::Build(t)) = q.hints.iter().find(|h| matches!(h, Hint::Build(_))) {
        build = *t;
    }
    let cost = access_cost(access) + if q.join { hash(build) } else { 0.0 };
    (Plan { access, build }, cost, ignored)
}

pub(crate) fn matches(db: &Db, q: &Query, row: usize) -> bool {
    q.preds
        .iter()
        .all(|p| (p.lo..=p.hi).contains(&db.t[T].col[p.c][row]))
}

/// Execute a plan completely: (result count, work).
pub(crate) fn execute(db: &Db, q: &Query, plan: Plan) -> (u64, f64) {
    let (mut work, mut rows) = (0.0, vec![]);
    match plan.access {
        Access::Seq => {
            for r in 0..NT {
                work += 1.0;
                if matches(db, q, r) {
                    rows.push(r);
                }
            }
        }
        Access::Idx(c) => {
            let idx = db.t[T].idx[c].as_ref().expect("plan uses a dropped index");
            let p = q.preds.iter().find(|p| p.c == c).unwrap();
            work += 2.0;
            let (lo, hi) = (
                idx.partition_point(|e| e.0 < p.lo),
                idx.partition_point(|e| e.0 <= p.hi),
            );
            for &(_, r) in &idx[lo..hi] {
                work += 4.0;
                if matches(db, q, r as usize) {
                    rows.push(r as usize);
                }
            }
        }
    }
    if !q.join {
        return (rows.len() as u64, work);
    }
    let count = if plan.build == T {
        work += 1.5 * rows.len() as f64 + NU as f64;
        let mut ht: HashMap<i64, u64> = HashMap::new();
        rows.iter()
            .for_each(|&r| *ht.entry(db.t[T].col[2][r]).or_default() += 1);
        db.t[U].col[2]
            .iter()
            .map(|c| ht.get(c).copied().unwrap_or(0))
            .sum()
    } else {
        work += 1.5 * NU as f64 + rows.len() as f64;
        let mut ht: HashMap<i64, u64> = HashMap::new();
        db.t[U].col[2]
            .iter()
            .for_each(|&c| *ht.entry(c).or_default() += 1);
        rows.iter()
            .map(|&r| ht.get(&db.t[T].col[2][r]).copied().unwrap_or(0))
            .sum()
    };
    (count, work)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::gen_db;

    #[test]
    fn every_access_path_returns_the_same_count_for_different_work() {
        let db = gen_db(1);
        let q = Query {
            preds: vec![Pred {
                c: 0,
                lo: 100,
                hi: 120,
            }],
            join: true,
            hints: vec![],
        };
        let seq = execute(
            &db,
            &q,
            Plan {
                access: Access::Seq,
                build: T,
            },
        );
        let idx = execute(
            &db,
            &q,
            Plan {
                access: Access::Idx(0),
                build: U,
            },
        );
        assert_eq!(seq.0, idx.0);
        assert!(idx.1 < seq.1, "84 index entries cost less than 40,000 rows");
        assert_eq!(optimise(&db, &q).0.access, Access::Idx(0));
    }

    #[test]
    fn an_index_hint_on_a_column_without_an_index_is_ignored() {
        let db = gen_db(1);
        let q = Query {
            preds: vec![Pred { c: 2, lo: 3, hi: 3 }],
            join: false,
            hints: vec![Hint::Index(2)],
        };
        let (plan, _, ignored) = optimise(&db, &q);
        assert!(ignored);
        assert_eq!(
            plan.access,
            Access::Seq,
            "c has no index, so the scan is all that is left"
        );
    }
}
