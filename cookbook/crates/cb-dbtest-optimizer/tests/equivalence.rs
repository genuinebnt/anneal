//! Shape 1: correctness. Whatever plan the optimizer chooses, `run` must return the rows of the brute-force answer.
use dbtest_kit::Rng;
use dbtest_optimizer::{oracle::answer, world::World};
use query_optimizer::{optimize, run};

fn sorted(mut v: Vec<Vec<i64>>) -> Vec<Vec<i64>> {
    v.sort();
    v
}

#[test]
fn optimized_plans_return_the_brute_force_answer() {
    let mut nonempty = 0;
    let mut total = 0;
    for seed in 0..60 {
        let mut rng = Rng::new(seed);
        let w = World::random(&mut rng, 12);
        let db = w.db(&[0, 1]); // an index on k and on fk
        for _ in 0..25 {
            let q = w.query(&mut rng);
            let plan = optimize(&q, db.catalog()).unwrap();
            let got = sorted(run(&plan, &db));
            let want = answer(&w.data, &q.tables, &q.pred, &q.out);
            assert_eq!(got, want, "seed {seed}: tables {:?} pred {:?}", q.tables, q.pred);
            total += 1;
            nonempty += !want.is_empty() as usize;
        }
    }
    // A generator that makes only empty answers tests nothing: both sides agree on "no rows". Check the questions were real.
    assert!(nonempty * 3 > total, "only {nonempty} of {total} queries returned rows: the generator is too selective");
}

#[test]
fn the_answer_does_not_depend_on_the_physical_design() {
    // Invariance: indexes change the plan (index scan, index join, merge join), never the result.
    for seed in 100..130 {
        let mut rng = Rng::new(seed);
        let w = World::random(&mut rng, 12);
        let designs: [&[usize]; 4] = [&[], &[0], &[1], &[0, 1, 2]];
        let dbs: Vec<_> = designs.iter().map(|d| w.db(d)).collect();
        for _ in 0..20 {
            let q = w.query(&mut rng);
            let results: Vec<_> = dbs.iter().map(|db| sorted(run(&optimize(&q, db.catalog()).unwrap(), db))).collect();
            assert!(results.windows(2).all(|p| p[0] == p[1]), "seed {seed}: designs disagree for {:?}", q.pred);
        }
    }
}

#[test]
fn listing_the_tables_in_another_order_does_not_change_the_answer() {
    // Invariance: the FROM list is a set. The optimizer chooses the join order; the user's order must not leak into the result.
    for seed in 200..230 {
        let mut rng = Rng::new(seed);
        let w = World::random(&mut rng, 12);
        let db = w.db(&[0, 1]);
        for _ in 0..20 {
            let mut q = w.query(&mut rng);
            let before = sorted(run(&optimize(&q, db.catalog()).unwrap(), &db));
            rng.shuffle(&mut q.tables);
            let after = sorted(run(&optimize(&q, db.catalog()).unwrap(), &db));
            assert_eq!(before, after, "seed {seed}: table order changed the answer for {:?}", q.pred);
        }
    }
}

#[test]
fn index_paths_agree_with_the_oracle_on_tables_big_enough_to_use_them() {
    // On 12-row tables a sequential scan always wins, so no index plan is ever executed. Use tables big enough that the
    // cost model chooses index scans and index joins, and keep the oracle affordable: one or two tables, 1,200 rows each.
    use query_optimizer::{BinOp, ColRef, Expr, Query, bin, col, explained};
    let mut used_index = 0;
    for seed in 400..410 {
        let mut rng = Rng::new(seed);
        let w = World::random(&mut rng, 1200);
        let db = w.db(&[0, 1]);
        for _ in 0..30 {
            let lit = rng.below(1200) as i64;
            let pred = match rng.below(4) {
                0 => bin(BinOp::Eq, col(1, 0), Expr::Lit(lit)),
                1 => bin(BinOp::Le, col(1, 0), Expr::Lit(lit % 20)), // a range ending exactly on a key
                2 => bin(BinOp::Ge, col(1, 1), Expr::Lit(lit)),
                _ => Expr::In(Box::new(col(1, 0)), vec![lit, lit + 1, 5]),
            };
            let q = Query { tables: vec![1], pred, out: vec![ColRef { t: 1, c: 0 }, ColRef { t: 1, c: 1 }] };
            let plan = optimize(&q, db.catalog()).unwrap();
            used_index += explained(&plan, db.catalog()).contains("IndexScan") as usize;
            assert_eq!(sorted(run(&plan, &db)), answer(&w.data, &q.tables, &q.pred, &q.out), "seed {seed}: {:?}", q.pred);
        }
        // a join that is selective on one side: the optimizer should drive it through an index
        let join = Query {
            tables: vec![0, 1],
            pred: Expr::And(Box::new(bin(BinOp::Eq, col(1, 1), col(0, 0))), Box::new(bin(BinOp::Lt, col(0, 0), Expr::Lit(15)))),
            out: vec![ColRef { t: 0, c: 0 }, ColRef { t: 1, c: 0 }],
        };
        let plan = optimize(&join, db.catalog()).unwrap();
        used_index += explained(&plan, db.catalog()).contains("Index") as usize;
        assert_eq!(sorted(run(&plan, &db)), answer(&w.data, &join.tables, &join.pred, &join.out), "seed {seed}: selective join");
    }
    assert!(used_index > 20, "only {used_index} plans used an index: this test is not testing index code");
}
