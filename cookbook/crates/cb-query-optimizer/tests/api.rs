//! The public API, used the way a reader would use it: make two tables, write a query, optimize it, read the EXPLAIN
//! and run the plan.

use query_optimizer::{
    BinOp, ColRef, Expr, NULL, Query, and2, bin, col, explained, make_db, optimize, run, spec,
};

fn db() -> query_optimizer::Db {
    let people = (0..300).map(|i| vec![i, i % 7]).collect();
    let pets = (0..900).map(|i| vec![i, i % 300, i % 3]).collect();
    make_db(vec![
        spec("people", &["id", "team"], &[0], people),
        spec("pets", &["id", "owner", "kind"], &[1], pets),
    ])
}

#[test]
fn a_join_query_is_planned_explained_and_run() {
    let db = db();
    // SELECT people.id, pets.id FROM people, pets WHERE people.id = pets.owner AND people.team = 3 AND pets.kind = 0
    let q = Query {
        tables: vec![0, 1],
        pred: and2(
            bin(BinOp::Eq, col(0, 0), col(1, 1)),
            and2(
                bin(BinOp::Eq, col(0, 1), Expr::Lit(3)),
                bin(BinOp::Eq, col(1, 2), Expr::Lit(0)),
            ),
        ),
        out: vec![ColRef { t: 0, c: 0 }, ColRef { t: 1, c: 0 }],
    };
    let plan = optimize(&q, db.catalog()).unwrap();
    let text = explained(&plan, db.catalog());
    assert!(text.contains("Join"), "{text}");
    let rows = run(&plan, &db);
    let expect = (0..900)
        .filter(|i| (i % 300) % 7 == 3 && i % 3 == 0)
        .count();
    assert_eq!(rows.len(), expect);
    assert!(rows.iter().all(|r| r[0] % 7 == 3 && r[1] % 3 == 0));
}

#[test]
fn null_never_matches_a_comparison() {
    let db = make_db(vec![spec(
        "t",
        &["a"],
        &[0],
        vec![vec![1], vec![NULL], vec![3]],
    )]);
    let q = Query {
        tables: vec![0],
        pred: bin(BinOp::Lt, col(0, 0), Expr::Lit(10)),
        out: vec![ColRef { t: 0, c: 0 }],
    };
    let rows = run(&optimize(&q, db.catalog()).unwrap(), &db);
    assert_eq!(rows.len(), 2);
}

#[test]
fn a_query_it_cannot_plan_is_an_error_not_a_panic() {
    let db = db();
    let q = Query {
        tables: vec![],
        pred: Expr::Lit(1),
        out: vec![],
    };
    assert!(optimize(&q, db.catalog()).is_err());
}
