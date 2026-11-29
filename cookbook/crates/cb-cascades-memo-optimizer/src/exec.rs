//! Execution, to prove plans are CORRECT and not just cheap: run a plan on real rows, and run the query with no
//! optimiser at all as the reference.

use std::collections::HashMap;

use crate::memo::POp;
use crate::plan::Plan;
use crate::query::{Filter, MAXT, NCOL, Query, Row, bits, col_id};

pub(crate) type Db = Vec<Vec<[i64; NCOL]>>;

fn passes(f: &Filter, r: &Row) -> bool {
    (f.lo..=f.hi).contains(&r[col_id(f.t, f.col)])
}

fn scan(q: &Query, db: &Db, t: usize, fm: u32) -> Vec<Row> {
    db[t]
        .iter()
        .map(|vals| {
            let mut r = [0; MAXT * NCOL];
            r[t * NCOL..t * NCOL + NCOL].copy_from_slice(vals);
            r
        })
        .filter(|r| bits(fm).all(|i| passes(&q.filters[i], r)))
        .collect()
}

fn merged(l: &Row, r: &Row, rtables: u32) -> Row {
    let mut o = *l;
    for t in bits(rtables) {
        o[t * NCOL..t * NCOL + NCOL].copy_from_slice(&r[t * NCOL..t * NCOL + NCOL]);
    }
    o
}

pub(crate) fn exec(p: &Plan, q: &Query, db: &Db) -> Vec<Row> {
    match p.op {
        POp::Seq { t, fm } => scan(q, db, t, fm),
        POp::Index { t, fm } => {
            let mut v = scan(q, db, t, fm);
            v.sort_by_key(|r| r[col_id(t, 0)]); // an index yields rows in key order
            v
        }
        POp::Filter { fm } => exec(&p.kids[0], q, db)
            .into_iter()
            .filter(|r| bits(fm).all(|i| passes(&q.filters[i], r)))
            .collect(),
        POp::Sort { col } => {
            let mut v = exec(&p.kids[0], q, db);
            v.sort_by_key(|r| r[col]);
            v
        }
        POp::Hash | POp::NestedLoop | POp::Merge { .. } => {
            let (l, r) = (exec(&p.kids[0], q, db), exec(&p.kids[1], q, db));
            let (tl, tr) = (p.kids[0].tables(), p.kids[1].tables());
            let edges = q.edges_between(tl, tr);
            let ok = |a: &Row, b: &Row| edges.iter().all(|&(lc, rc)| a[lc] == b[rc]);
            let mut out = vec![];
            match p.op {
                POp::NestedLoop => {
                    for a in &l {
                        out.extend(r.iter().filter(|b| ok(a, b)).map(|b| merged(a, b, tr)));
                    }
                }
                POp::Hash => {
                    let (lc, rc) = edges[0];
                    let mut table: HashMap<i64, Vec<&Row>> = HashMap::new();
                    for b in &r {
                        table.entry(b[rc]).or_default().push(b);
                    }
                    for a in &l {
                        for b in table.get(&a[lc]).into_iter().flatten().filter(|b| ok(a, b)) {
                            out.push(merged(a, b, tr));
                        }
                    }
                }
                POp::Merge { lc, rc } => {
                    // a REAL merge: it trusts its inputs to be sorted, so a missing enforcer would be caught right here
                    assert!(
                        l.windows(2).all(|w| w[0][lc] <= w[1][lc]),
                        "MergeJoin left input is not sorted"
                    );
                    assert!(
                        r.windows(2).all(|w| w[0][rc] <= w[1][rc]),
                        "MergeJoin right input is not sorted"
                    );
                    let (mut i, mut j) = (0, 0);
                    while i < l.len() && j < r.len() {
                        match l[i][lc].cmp(&r[j][rc]) {
                            std::cmp::Ordering::Less => i += 1,
                            std::cmp::Ordering::Greater => j += 1,
                            std::cmp::Ordering::Equal => {
                                let k = l[i][lc];
                                let ie = i + l[i..].iter().take_while(|x| x[lc] == k).count();
                                let je = j + r[j..].iter().take_while(|x| x[rc] == k).count();
                                for a in &l[i..ie] {
                                    out.extend(
                                        r[j..je]
                                            .iter()
                                            .filter(|b| ok(a, b))
                                            .map(|b| merged(a, b, tr)),
                                    );
                                }
                                (i, j) = (ie, je);
                            }
                        }
                    }
                }
                _ => unreachable!(),
            }
            out
        }
    }
}

/// REFERENCE: no optimiser at all. Tables in index order, filters at the scan, join predicates the moment both sides exist.
pub(crate) fn naive(q: &Query, db: &Db) -> Vec<Row> {
    let mut rows = vec![[0i64; MAXT * NCOL]];
    let mut present = 0u32;
    for t in 0..q.n {
        let base = scan(q, db, t, q.filters_of(1 << t));
        let edges = q.edges_between(present, 1 << t);
        let mut next = vec![];
        for a in &rows {
            for b in &base {
                if edges.iter().all(|&(lc, rc)| a[lc] == b[rc]) {
                    next.push(merged(a, b, 1 << t));
                }
            }
        }
        rows = next;
        present |= 1 << t;
    }
    rows
}

pub(crate) fn sorted(mut v: Vec<Row>) -> Vec<Row> {
    v.sort();
    v
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::corpus::{Rng, gen_db, random_query};
    use crate::search::Optimizer;

    #[test]
    fn the_chosen_plan_returns_the_rows_of_the_unoptimised_query() {
        let mut rng = Rng::new(7);
        for _ in 0..20 {
            let q = random_query(&mut rng, 4);
            let db = gen_db(&q, &mut rng);
            let plan = Optimizer::new(&q, true).run();
            assert_eq!(sorted(exec(&plan, &q, &db)), sorted(naive(&q, &db)));
        }
    }
}
