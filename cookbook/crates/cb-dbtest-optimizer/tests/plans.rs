//! Shape 3: plan stability. A change of plan is not a bug by itself, but it must never be an accident. PostgreSQL's regression
//! tests print EXPLAIN with `COSTS OFF` so the shape of the plan is pinned and a planner change shows as a diff. Here the
//! database is fixed by a seed, so the whole EXPLAIN, estimates and costs included, is a golden file.
use dbtest_kit::Rng;
use dbtest_optimizer::world::World;
use query_optimizer::{BinOp, ColRef, Expr, Query, bin, col, explained, optimize};

fn transcript() -> String {
    let w = World::random(&mut Rng::new(42), 3000);
    let mut out = String::new();
    for (name, design) in [("no indexes", vec![]), ("indexes on k and fk", vec![0, 1])] {
        let db = w.db(&design);
        let queries: [(&str, Query); 3] = [
            ("point lookup", Query { tables: vec![1], pred: bin(BinOp::Eq, col(1, 0), Expr::Lit(7)), out: vec![ColRef { t: 1, c: 2 }] }),
            ("two-table join", Query { tables: vec![0, 1], pred: bin(BinOp::Eq, col(1, 1), col(0, 0)), out: vec![ColRef { t: 0, c: 0 }, ColRef { t: 1, c: 0 }] }),
            (
                "three-table join, one filter",
                Query {
                    tables: vec![0, 1, 2],
                    pred: Expr::And(
                        Box::new(Expr::And(Box::new(bin(BinOp::Eq, col(1, 1), col(0, 0))), Box::new(bin(BinOp::Eq, col(2, 1), col(1, 0))))),
                        Box::new(bin(BinOp::Lt, col(0, 2), Expr::Lit(2))),
                    ),
                    out: vec![ColRef { t: 2, c: 0 }],
                },
            ),
        ];
        for (qn, q) in queries {
            out.push_str(&format!("-- {name}: {qn}\n{}\n", explained(&optimize(&q, db.catalog()).unwrap(), db.catalog())));
        }
    }
    out
}

#[test]
fn explain_output_matches_the_golden_file() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/plans.out");
    let actual = transcript();
    if std::env::var("UPDATE_EXPECTED").is_ok() {
        std::fs::write(&path, &actual).unwrap();
        return;
    }
    let expected = std::fs::read_to_string(&path).expect("run with UPDATE_EXPECTED=1, then review the plans");
    assert_eq!(expected, actual, "a plan changed: if intended, UPDATE_EXPECTED=1 and review the diff");
}

#[test]
fn planning_is_deterministic() {
    assert_eq!(transcript(), transcript(), "two plannings of the same queries differ: iteration order of a hash map leaked into a plan?");
}
