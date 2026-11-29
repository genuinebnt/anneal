//! Regressions: each check here failed on an earlier version of this file. NULL, the ends of i64, constant
//! folding (differential, with NULL in IN lists and numbers under AND/OR), empty tables, refused queries and
//! EXPLAIN brackets.

use crate::catalog::{ColRef, ColStats};
use crate::checks::generate::uses_index;
use crate::data::{make_db, spec};
use crate::estimate::{NO_VALUES, bounds};
use crate::exec::{run, sorted};
use crate::explain::show;
use crate::expr::Expr::*;
use crate::expr::{BinOp, Expr, and2, bin, col, eval, or2};
use crate::join_order::optimize;
use crate::logical::{Query, naive_logical};
use crate::physical::naive_physical;
use crate::rules::fold;
use crate::util::{NULL, Rng, Row};

/// Values that make folding hard: NULL, the ends of i64, and numbers that are true but not 1.
const AWKWARD: [i64; 8] = [NULL, NULL + 1, i64::MAX, -1, 0, 1, 2, 5];

/// A random expression over the columns of one table, NOT limited to well-typed conditions: AND and OR get numbers,
/// IN lists hold NULL, and arithmetic overflows.
fn awkward_expr(rng: &mut Rng, t: usize, depth: usize) -> Expr {
    let value = |rng: &mut Rng| AWKWARD[rng.below(AWKWARD.len() as u64) as usize];
    if depth == 0 {
        return if rng.chance(0.5) {
            col(t, rng.below(2) as usize)
        } else {
            Lit(value(rng))
        };
    }
    let sub = |rng: &mut Rng| awkward_expr(rng, t, depth - 1);
    match rng.below(6) {
        0 => {
            let ops = [
                BinOp::Eq,
                BinOp::Ne,
                BinOp::Lt,
                BinOp::Le,
                BinOp::Gt,
                BinOp::Ge,
                BinOp::Add,
                BinOp::Mul,
            ];
            let op = ops[rng.below(8) as usize];
            let a = sub(rng);
            bin(op, a, sub(rng))
        }
        1 => {
            let a = sub(rng);
            and2(a, sub(rng))
        }
        2 => {
            let a = sub(rng);
            or2(a, sub(rng))
        }
        3 => {
            let a = sub(rng);
            In(Box::new(a), vec![value(rng), value(rng)])
        }
        _ => awkward_expr(rng, t, 0),
    }
}

/// Differential check of the folding function alone: the same value on every row.
fn fold_agrees_with_eval() {
    let mut rng = Rng::new(0xF01D);
    let schema = [ColRef { t: 0, c: 0 }, ColRef { t: 0, c: 1 }];
    for _ in 0..40_000 {
        let e = awkward_expr(&mut rng, 0, 3);
        let folded = fold(&e);
        for _ in 0..4 {
            let row = [
                AWKWARD[rng.below(8) as usize],
                AWKWARD[rng.below(8) as usize],
            ];
            assert_eq!(
                eval(&folded, &row, &schema),
                eval(&e, &row, &schema),
                "{e:?} folded to {folded:?} on {row:?}"
            );
        }
    }
}

/// Differential check of the whole pipeline on the same kind of predicate, with an index on the first column.
fn folded_queries_agree_with_naive() {
    let mut rng = Rng::new(0xD1FF);
    for _ in 0..4_000 {
        let rows = (0..1 + rng.below(6))
            .map(|_| {
                vec![
                    AWKWARD[rng.below(8) as usize],
                    AWKWARD[rng.below(8) as usize],
                ]
            })
            .collect();
        let db = make_db(vec![spec("t", &["a", "b"], &[0], rows)]);
        let mut pred = awkward_expr(&mut rng, 0, 3);
        if rng.chance(0.5) {
            let more = awkward_expr(&mut rng, 0, 2);
            pred = and2(pred, more);
        }
        let q = Query {
            tables: vec![0],
            pred,
            out: vec![ColRef { t: 0, c: 0 }, ColRef { t: 0, c: 1 }],
        };
        let naive = sorted(run(&naive_physical(&naive_logical(&q), &db.cat), &db));
        let plan = optimize(&q, &db.cat).expect("a valid query");
        assert_eq!(
            sorted(run(&plan, &db)),
            naive,
            "{:?} over {:?}",
            q.pred,
            db.data[0]
        );
    }
}

/// (h) Each check here failed on an earlier version of this file.
pub fn regressions() {
    let schema = [ColRef { t: 0, c: 0 }];
    let plus_two = bin(BinOp::Add, col(0, 0), Lit(2));
    assert_eq!(
        eval(&bin(BinOp::Lt, plus_two, Lit(0)), &[NULL], &schema),
        0,
        "NULL + 2 is NULL, so it is not below 0"
    );
    assert_eq!(
        eval(&and2(col(0, 0), Lit(1)), &[NULL], &schema),
        0,
        "a NULL condition does not hold"
    );

    let arith = |op: BinOp, a: i64, b: i64| eval(&bin(op, Lit(a), Lit(b)), &[], &[]);
    // none of these wraps to the NULL sentinel itself, so a wrapping operator is noticed
    assert_eq!(arith(BinOp::Add, i64::MAX, 2), NULL, "overflow of +");
    assert_eq!(arith(BinOp::Add, NULL + 1, -3), NULL, "underflow of +");
    assert_eq!(arith(BinOp::Mul, i64::MAX, 2), NULL, "overflow of *");
    assert_eq!(arith(BinOp::Add, 2, 3), 5);
    assert_eq!(arith(BinOp::Mul, -4, 3), -12);
    assert_eq!(
        bounds(BinOp::Gt, i64::MAX),
        NO_VALUES,
        "nothing is above i64::MAX"
    );
    for op in [BinOp::Eq, BinOp::Lt, BinOp::Le, BinOp::Gt, BinOp::Ge] {
        assert_eq!(bounds(op, NULL), NO_VALUES, "{op:?} NULL");
    }
    fold_agrees_with_eval();
    folded_queries_agree_with_naive();

    let mut rows: Vec<Row> = (0..5000).map(|i| vec![i]).collect();
    rows.push(vec![NULL]);
    let db = make_db(vec![spec("t", &["a"], &[0], rows)]);
    let query = |pred: Expr| Query {
        tables: vec![0],
        pred,
        out: vec![ColRef { t: 0, c: 0 }],
    };
    let count = |pred: Expr| run(&optimize(&query(pred), &db.cat).expect("valid"), &db).len();
    for (op, v) in [(BinOp::Gt, i64::MAX), (BinOp::Lt, NULL), (BinOp::Gt, NULL)] {
        assert_eq!(count(bin(op, col(0, 0), Lit(v))), 0, "{op:?} {v}");
    }
    // the index consumes both conjuncts: the comparison with NULL must still empty the range
    for op in [BinOp::Ge, BinOp::Gt] {
        let pred = and2(
            bin(op, col(0, 0), Lit(NULL)),
            bin(BinOp::Le, col(0, 0), Lit(3)),
        );
        let plan = optimize(&query(pred.clone()), &db.cat).expect("valid");
        assert!(uses_index(&plan), "this check needs the index path");
        assert_eq!(count(pred), 0, "a {op:?} NULL AND a <= 3");
    }

    let empty = ColStats::analyze(&[], 0);
    assert_eq!(empty.null_frac, 0.0, "an empty column is not NaN");

    let many = make_db(
        (0..33)
            .map(|i| spec(&format!("t{i}"), &["x"], &[], vec![vec![1]]))
            .collect(),
    );
    let refused = |tables: Vec<usize>| {
        let first = tables.first().copied().unwrap_or(0);
        let q = Query {
            tables,
            pred: Lit(1),
            out: vec![ColRef { t: first, c: 0 }],
        };
        optimize(&q, &many.cat).is_err()
    };
    assert!(refused(vec![32]), "table id beyond the bitmask");
    assert!(refused((0..13).collect()), "too many tables for the DP");
    assert!(refused(vec![0, 0]), "self-join");
    assert!(refused(vec![]), "no tables");
    assert!(!refused(vec![0, 1]));

    let text = show(
        &bin(BinOp::Mul, bin(BinOp::Add, col(0, 0), Lit(1)), Lit(NULL)),
        &db.cat,
    );
    assert_eq!(text, "(t.a + 1) * NULL");
}
