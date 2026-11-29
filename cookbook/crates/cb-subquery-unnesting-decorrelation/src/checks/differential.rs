//! The differential test (600 random databases and queries, unnested == naive, no dependent join left, the no-fix
//! variant caught) and the cost table on a larger database.

use crate::checks::random::{Rng, rand_body, rand_shape, rand_table};
use crate::decorrelate::unnested;
use crate::exec::{Db, run};
use crate::expr::{AggFn, Op, Row};
use crate::plan::has_depjoin;
use crate::shapes::{SHAPE_NAMES, Shape, eq_body, naive_plan};

/// 600 random (database, query) pairs: the unnested plan must reproduce the naive result exactly.
pub fn differential(rng: &mut Rng) {
    println!("--- 4. differential test: 600 random databases x queries, all 10 shapes ---");
    let mut tally = [(0u32, 0u64, 0u64); 10];
    let (mut nonempty, mut nulls_seen, mut bug_differs) = (0, 0, 0);
    for i in 0..600 {
        let db = Db {
            t: [rand_table(rng, 8), rand_table(rng, 10)],
        };
        let shape = rand_shape(rng, i);
        let body = rand_body(rng);
        let naive = naive_plan(shape, &body);
        let good = unnested(&naive, true);
        assert!(!has_depjoin(&good), "dependent join survived for {shape:?}");
        let ((n, wn), (g, wg)) = (run(&naive, &db), run(&good, &db));
        assert_eq!(
            n,
            g,
            "mismatch for {shape:?} body corr {} local {:?} union {} selfjoin {}",
            body.corr,
            body.local,
            body.union2.is_some(),
            body.selfjoin
        );
        let (b, _) = run(&unnested(&naive, false), &db);
        if b != n {
            bug_differs += 1;
        }
        nonempty += !n.is_empty() as u32;
        nulls_seen += n.iter().any(|r| r.contains(&None)) as u32;
        let t = &mut tally[i % 10];
        *t = (t.0 + 1, t.1 + wn, t.2 + wg);
    }
    println!(
        "  {:<14}{:>8}{:>16}{:>16}",
        "shape", "queries", "naive rows", "unnested rows"
    );
    for (name, (q, wn, wg)) in SHAPE_NAMES.iter().zip(tally) {
        println!("  {name:<14}{q:>8}{wn:>16}{wg:>16}");
    }
    println!(
        "  non-empty results: {nonempty}/600, results containing NULL: {nulls_seen}, queries where the no-COUNT-fix variant is WRONG: {bug_differs}\n"
    );
    assert!(
        nonempty > 300 && nulls_seen > 50,
        "the generator must exercise real results and NULLs"
    );
    assert!(
        bug_differs > 0,
        "disabling the COUNT fix must be caught by at least one random query"
    );
}

/// Same shapes on a larger database: re-execution costs |R| x cost(S); the unnested plan hashes once.
pub fn scale_demo(rng: &mut Rng) {
    println!(
        "--- 5. cost: rows processed, naive re-execution vs unnested (|R| = 300, |S| = 600, equality correlation) ---"
    );
    let big = |rng: &mut Rng, n: usize| -> Vec<Row> {
        (0..n)
            .map(|_| vec![Some(rng.below(60) as i64), Some(rng.below(60) as i64)])
            .collect()
    };
    let db = Db {
        t: [big(rng, 300), big(rng, 600)],
    };
    let shapes = [
        Shape::ScalarWhere(AggFn::CountStar, Op::Gt),
        Shape::ScalarSelect(AggFn::Sum),
        Shape::Exists,
        Shape::NotExists,
        Shape::In,
        Shape::NotIn,
        Shape::Any(Op::Lt),
        Shape::All(Op::Ge),
        Shape::Lateral,
        Shape::LeftLateral,
    ];
    println!(
        "  {:<14}{:>14}{:>16}{:>10}",
        "shape", "naive rows", "unnested rows", "ratio"
    );
    for (name, shape) in SHAPE_NAMES.iter().zip(shapes) {
        let naive = naive_plan(shape, &eq_body());
        let ((n, wn), (g, wg)) = (run(&naive, &db), run(&unnested(&naive, true), &db));
        assert_eq!(n, g, "scaled mismatch for {name}");
        println!(
            "  {name:<14}{wn:>14}{wg:>16}{:>9.1}x",
            wn as f64 / wg as f64
        );
        // Lateral output is identical in size for both, so require the saving only where X is the dominating cost.
        assert!(wg < wn, "unnesting should process fewer rows for {name}");
    }
    println!();
}
