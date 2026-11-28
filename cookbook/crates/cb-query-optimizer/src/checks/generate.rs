//! Random queries for the differential tests, and small plan inspectors the checks use.

use crate::catalog::ColRef;
use crate::data::Db;
use crate::expr::Expr::*;
use crate::expr::{BinOp, Expr, and_all, and2, bin, col, eval, or2};
use crate::logical::Query;
use crate::physical::{Op, Plan, full_schema};
use crate::util::{Rng, truthy};

pub(crate) fn rand_query(rng: &mut Rng, db: &Db, n: usize) -> Query {
    let mut ts: Vec<usize> = (0..db.cat.tables.len()).collect();
    for i in (1..ts.len()).rev() {
        ts.swap(i, rng.below(i as u64 + 1) as usize);
    }
    ts.truncate(n);
    let mut conj = Vec::new();
    for i in 1..n {
        // a random spanning tree of equi-join edges keeps the query connected
        let j = rng.below(i as u64) as usize;
        conj.push(bin(
            BinOp::Eq,
            col(ts[i], rng.below(2) as usize),
            col(ts[j], rng.below(2) as usize),
        ));
    }
    for _ in 0..rng.below(4) {
        let (t, c) = (ts[rng.below(n as u64) as usize], rng.below(3) as usize);
        let v = rng.range(0, [5, 7, 49][c]);
        let ops = [BinOp::Lt, BinOp::Le, BinOp::Gt, BinOp::Eq, BinOp::Ne];
        conj.push(match rng.below(6) {
            0 | 1 => bin(ops[rng.below(5) as usize], col(t, c), Lit(v)),
            2 => In(Box::new(col(t, c)), vec![v, v + 1, rng.range(0, 7)]),
            3 => or2(
                bin(BinOp::Lt, col(t, c), Lit(v)),
                bin(BinOp::Eq, col(t, c), Lit(rng.range(0, 7))),
            ),
            4 => bin(BinOp::Lt, bin(BinOp::Add, Lit(2), Lit(v % 3)), col(t, c)), // folds to `k < col`
            _ => [
                bin(BinOp::Eq, Lit(1), Lit(1)),
                bin(BinOp::Gt, Lit(1), Lit(2)),
                and2(
                    bin(BinOp::Eq, Lit(2), Lit(2)),
                    bin(BinOp::Ge, col(t, c), Lit(0)),
                ),
            ][rng.below(3) as usize]
                .clone(),
        });
    }
    for i in (1..conj.len()).rev() {
        conj.swap(i, rng.below(i as u64 + 1) as usize);
    }
    let all: Vec<ColRef> = ts
        .iter()
        .flat_map(|&t| (0..3).map(move |c| ColRef { t, c }))
        .collect();
    let out = (0..rng.range(2, 4))
        .map(|_| all[rng.below(all.len() as u64) as usize])
        .collect();
    Query {
        tables: ts,
        pred: and_all(&conj),
        out,
    }
}

pub(crate) fn count_ops(p: &Plan, f: &dyn Fn(&Op) -> bool) -> usize {
    f(&p.op) as usize + p.kids.iter().map(|k| count_ops(k, f)).sum::<usize>()
}
pub(crate) fn uses_index(p: &Plan) -> bool {
    count_ops(p, &|o| matches!(o, Op::IndexScan { .. })) > 0
}
pub(crate) fn hash_builds_smaller(p: &Plan) -> bool {
    let ok =
        !matches!(p.op, Op::HashJoin { .. }) || p.kids[1].rows <= p.kids[0].rows * (1.0 + 1e-9);
    ok && p.kids.iter().all(hash_builds_smaller)
}

pub(crate) fn actual_count(db: &Db, t: usize, e: &Expr) -> f64 {
    let schema = full_schema(&db.cat, t);
    db.data[t]
        .iter()
        .filter(|r| truthy(eval(e, r, &schema)))
        .count() as f64
}
