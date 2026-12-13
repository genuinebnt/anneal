//! The executor. It counts every row it processes, so plans can be compared by work. Joins hash on their equality
//! conjuncts when they have any. A dependent join re-runs its right side for every outer row: the nested-loop meaning
//! that defines what a correlated subquery returns.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use crate::expr::Expr::*;
use crate::expr::{Expr, Op, Row, V, eval};
use crate::plan::Plan::*;
use crate::plan::{Kind, Plan};

pub(crate) struct Db {
    pub(crate) t: [Vec<Row>; 2],
}
#[derive(Default)]
struct Stats {
    work: u64,
}

/// Equality conjuncts `left col = right col` of a join condition: they let the executor hash instead of nested-loop.
fn equi_keys(cond: &Expr, nl: usize, out: &mut Vec<(usize, usize)>) {
    match cond {
        And(es) => es.iter().for_each(|e| equi_keys(e, nl, out)),
        NullEq(a, b) | Cmp(Op::Eq, a, b) => {
            if let (Col(i), Col(j)) = (&**a, &**b) {
                if *i < nl && *j >= nl {
                    out.push((*i, *j - nl));
                } else if *j < nl && *i >= nl {
                    out.push((*j, *i - nl));
                }
            }
        }
        _ => {}
    }
}

/// Combine one left row with the right rows that matched it, per join kind (shared by Join and the naive DepJoin).
fn combine(kind: Kind, l: &Row, matches: &[Row], r_arity: usize) -> Vec<Row> {
    match kind {
        Kind::Inner => matches.iter().map(|m| [l.as_slice(), m].concat()).collect(),
        Kind::Left if matches.is_empty() => vec![[l.clone(), vec![None; r_arity]].concat()],
        Kind::Left => matches.iter().map(|m| [l.as_slice(), m].concat()).collect(),
        Kind::Semi => {
            if matches.is_empty() {
                vec![]
            } else {
                vec![l.clone()]
            }
        }
        Kind::Anti => {
            if matches.is_empty() {
                vec![l.clone()]
            } else {
                vec![]
            }
        }
    }
}

fn exec(p: &Plan, db: &Db, outer_row: &[V], st: &mut Stats) -> Vec<Row> {
    match p {
        Scan(t) => {
            st.work += db.t[*t].len() as u64;
            db.t[*t].clone()
        }
        Select(e, c) => {
            let rows = exec(c, db, outer_row, st);
            st.work += rows.len() as u64;
            rows.into_iter()
                .filter(|r| eval(e, r, outer_row) == Some(1))
                .collect()
        }
        Project(es, c) => {
            let rows = exec(c, db, outer_row, st);
            st.work += rows.len() as u64;
            rows.iter()
                .map(|r| es.iter().map(|e| eval(e, r, outer_row)).collect())
                .collect()
        }
        Join { kind, cond, l, r } => {
            let (lr, rr) = (exec(l, db, outer_row, st), exec(r, db, outer_row, st));
            let (nl, nr) = (l.arity(), r.arity());
            let mut keys = vec![];
            equi_keys(cond, nl, &mut keys);
            // Hash the right side on the key columns; with no keys every right row is a candidate (nested loop).
            let mut buckets: HashMap<Vec<V>, Vec<usize>> = HashMap::new();
            for (i, row) in rr.iter().enumerate() {
                buckets
                    .entry(keys.iter().map(|&(_, j)| row[j]).collect())
                    .or_default()
                    .push(i);
            }
            let all: Vec<usize> = (0..rr.len()).collect();
            let none: Vec<usize> = vec![];
            st.work += (lr.len() + rr.len()) as u64;
            let mut out = vec![];
            for left in &lr {
                let cands = if keys.is_empty() {
                    &all
                } else {
                    let k: Vec<V> = keys.iter().map(|&(i, _)| left[i]).collect();
                    buckets.get(&k).unwrap_or(&none)
                };
                st.work += cands.len() as u64;
                let matched: Vec<Row> = cands
                    .iter()
                    .filter(|&&i| {
                        eval(cond, &[left.as_slice(), &rr[i]].concat(), outer_row) == Some(1)
                    })
                    .map(|&i| rr[i].clone())
                    .collect();
                out.extend(combine(*kind, left, &matched, nr));
            }
            out
        }
        DepJoin { kind, l, r } => {
            let lr = exec(l, db, outer_row, st);
            let nr = r.arity();
            let mut out = vec![];
            for left in &lr {
                // THE nested-loop semantics: re-run the whole right side for every single outer row.
                let matched = exec(r, db, left, st);
                out.extend(combine(*kind, left, &matched, nr));
            }
            out
        }
        Agg { group, aggs, input } => {
            let rows = exec(input, db, outer_row, st);
            st.work += rows.len() as u64;
            let mut groups: BTreeMap<Vec<V>, Vec<Vec<V>>> = BTreeMap::new();
            for row in &rows {
                let key = group.iter().map(|&g| row[g]).collect();
                let e = groups
                    .entry(key)
                    .or_insert_with(|| vec![vec![]; aggs.len()]);
                for (i, (_, ex)) in aggs.iter().enumerate() {
                    e[i].push(eval(ex, row, outer_row));
                }
            }
            // A scalar aggregate (no GROUP BY) over an empty input still yields one row: the root of the COUNT bug.
            if group.is_empty() && groups.is_empty() {
                groups.insert(vec![], vec![vec![]; aggs.len()]);
            }
            groups
                .into_iter()
                .map(|(mut k, cols)| {
                    k.extend(
                        aggs.iter()
                            .enumerate()
                            .map(|(i, (f, _))| f.finish(&cols[i])),
                    );
                    k
                })
                .collect()
        }
        Union(a, b) => {
            let mut x = exec(a, db, outer_row, st);
            x.extend(exec(b, db, outer_row, st));
            st.work += x.len() as u64;
            x
        }
        Distinct(c) => {
            let rows = exec(c, db, outer_row, st);
            st.work += rows.len() as u64;
            rows.into_iter()
                .collect::<BTreeSet<_>>()
                .into_iter()
                .collect()
        }
    }
}

pub(crate) fn run(p: &Plan, db: &Db) -> (Vec<Row>, u64) {
    let mut st = Stats::default();
    let mut rows = exec(p, db, &[], &mut st);
    rows.sort();
    (rows, st.work)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::expr::{AggFn, Op, cmp, col, lit, outer};
    use crate::plan::bx;

    fn db(r: usize, s: usize) -> Db {
        let t = |n: usize| (0..n as i64).map(|i| vec![Some(i % 3), Some(i)]).collect();
        Db { t: [t(r), t(s)] }
    }

    #[test]
    fn a_scalar_aggregate_over_nothing_still_returns_one_row() {
        let empty = Select(lit(0), bx(Scan(1)));
        let p = Agg {
            group: vec![],
            aggs: vec![(AggFn::CountStar, col(0))],
            input: bx(empty),
        };
        assert_eq!(run(&p, &db(0, 5)).0, vec![vec![Some(0)]]);
        let grouped = Agg {
            group: vec![0],
            aggs: vec![(AggFn::CountStar, col(0))],
            input: bx(Select(lit(0), bx(Scan(1)))),
        };
        assert_eq!(
            run(&grouped, &db(0, 5)).0,
            Vec::<Row>::new(),
            "a GROUP BY over nothing has no groups"
        );
    }

    #[test]
    fn a_dependent_join_reruns_its_right_side_per_outer_row() {
        let x = Select(cmp(Op::Eq, col(0), outer(0)), bx(Scan(1)));
        let p = DepJoin {
            kind: Kind::Semi,
            l: bx(Scan(0)),
            r: bx(x),
        };
        let (_, small) = run(&p, &db(10, 30));
        let (_, big) = run(&p, &db(20, 30));
        assert!(
            big > small * 3 / 2,
            "work grows with |L| x |S|: {small} -> {big}"
        );
    }
}
