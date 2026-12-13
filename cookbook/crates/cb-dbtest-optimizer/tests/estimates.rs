//! Shape 2: quality. Estimates are not exact, so the test is a bound, not an equality. The statistic is the q-error:
//! max(estimate/actual, actual/estimate), always >= 1, symmetric in over- and under-estimation (Moerkotte, Leis).
use dbtest_kit::{Rng, invariant::q_error};
use dbtest_optimizer::world::{COLS, World};
use query_optimizer::{BinOp, ColRef, Expr, Query, bin, col, optimize, run};

fn single(db: &query_optimizer::Db, pred: Expr) -> (f64, f64) {
    let q = Query { tables: vec![1], pred, out: vec![ColRef { t: 1, c: 0 }] };
    let plan = optimize(&q, db.catalog()).unwrap();
    (plan.estimated_rows(), run(&plan, db).len() as f64)
}

#[test]
fn single_column_filters_are_estimated_within_a_small_factor() {
    // One column, one literal: the histogram has the answer. A regression here means statistics collection broke.
    let mut worst = 1.0f64;
    for seed in 0..20 {
        let mut rng = Rng::new(seed);
        let w = World::random(&mut rng, 400);
        let db = w.db(&[]);
        for lit in 0..6 {
            for op in [BinOp::Eq, BinOp::Lt, BinOp::Ge] {
                let (est, actual) = single(&db, bin(op, col(1, 2), Expr::Lit(lit)));
                worst = worst.max(q_error(est, actual));
            }
        }
    }
    println!("worst single-column q-error: {worst:.2}");
    assert!(worst < 4.0, "worst q-error {worst}: the per-column estimate has regressed");
}

#[test]
fn correlated_predicates_break_the_independence_assumption() {
    // A CHARACTERIZATION of a known limit. Two predicates on perfectly correlated columns (`v = x AND v + 0 = x` is one
    // condition written twice) are multiplied as if independent, so the estimate falls far below the truth.
    let mut rng = Rng::new(5);
    let w = World::random(&mut rng, 600);
    let db = w.db(&[]);
    let one = bin(BinOp::Eq, col(1, 2), Expr::Lit(0));
    let twice = Expr::And(Box::new(one.clone()), Box::new(bin(BinOp::Eq, bin(BinOp::Add, col(1, 2), Expr::Lit(0)), Expr::Lit(0))));
    let (e1, a1) = single(&db, one);
    let (e2, a2) = single(&db, twice);
    assert_eq!(a1, a2, "the same condition twice must select the same rows");
    println!("one: est {e1:.0} actual {a1}; twice: est {e2:.0} actual {a2}");
    assert!(q_error(e1, a1) < 3.0);
    assert!(e2 < e1 * 0.8, "if the estimate for a repeated condition no longer shrinks, the optimizer learned correlations: update this test");
}

#[test]
fn join_estimates_stay_in_the_right_decade_for_foreign_key_joins() {
    let mut errs = Vec::new();
    for seed in 0..15 {
        let mut rng = Rng::new(seed);
        let w = World::random(&mut rng, 300);
        let db = w.db(&[0, 1]);
        let q = Query { tables: vec![0, 1], pred: bin(BinOp::Eq, col(1, 1), col(0, 0)), out: vec![ColRef { t: 0, c: 0 }, ColRef { t: 1, c: 0 }] };
        let plan = optimize(&q, db.catalog()).unwrap();
        errs.push(q_error(plan.estimated_rows(), run(&plan, &db).len() as f64));
    }
    errs.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let median = errs[errs.len() / 2];
    println!("join q-errors: median {median:.2}, max {:.2} ({} columns: {COLS:?})", errs.last().unwrap(), COLS.len());
    assert!(median < 3.0, "median join q-error {median}");
}

#[test]
fn an_index_never_makes_the_estimated_cost_worse() {
    // Monotonicity: with an index available the optimizer may pick it or not, but the best plan's cost cannot rise.
    for seed in 300..330 {
        let mut rng = Rng::new(seed);
        let w = World::random(&mut rng, 200);
        let (plain, indexed) = (w.db(&[]), w.db(&[0, 1, 2]));
        for _ in 0..15 {
            let q = w.query(&mut rng);
            let (a, b) = (optimize(&q, plain.catalog()).unwrap().estimated_cost(), optimize(&q, indexed.catalog()).unwrap().estimated_cost());
            assert!(b <= a * 1.0000001, "seed {seed}: indexes raised the estimated cost from {a} to {b} for {:?}", q.pred);
        }
    }
}
