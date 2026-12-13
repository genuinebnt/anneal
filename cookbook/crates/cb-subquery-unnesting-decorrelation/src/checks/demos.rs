//! The three worked cases, each printed and checked: the COUNT bug, NOT IN with a NULL, and EXISTS and LATERAL.

use crate::decorrelate::unnested;
use crate::exec::{Db, run};
use crate::expr::Expr::*;
use crate::expr::{AggFn, Op, Row, V, cmp, col, outer};
use crate::plan::show;
use crate::shapes::{Body, Shape, eq_body, naive_plan};

fn rows(v: &[[V; 2]]) -> Vec<Row> {
    v.iter().map(|r| r.to_vec()).collect()
}

// ---------- demos and checks ----------
pub fn demo_count_bug() {
    println!(
        "--- 1. the COUNT bug: SELECT * FROM R WHERE b = (SELECT COUNT(*) FROM S WHERE c = R.a) ---"
    );
    let db = Db {
        t: [
            rows(&[[Some(1), Some(0)], [Some(2), Some(0)], [Some(3), Some(0)]]),
            rows(&[[Some(1), Some(5)]]),
        ],
    };
    let naive = naive_plan(Shape::ScalarWhere(AggFn::CountStar, Op::Eq), &eq_body());
    show("naive plan (dependent join)", &naive);
    let good = unnested(&naive, true);
    show(
        "unnested plan (with COUNT fix: left join + CASE marker IS NULL THEN 0)",
        &good,
    );
    let buggy = unnested(&naive, false);
    let (n, wn) = run(&naive, &db);
    let (g, wg) = run(&good, &db);
    let (bad, _) = run(&buggy, &db);
    println!(
        "  naive    -> {n:?}  (rows processed {wn})\n  unnested -> {g:?}  (rows processed {wg})\n  no-fix   -> {bad:?}  <- rows 2 and 3 (count 0) are lost\n"
    );
    assert_eq!(n, rows(&[[Some(2), Some(0)], [Some(3), Some(0)]]));
    assert_eq!(g, n);
    assert_ne!(
        bad, n,
        "the COUNT bug must be reproducible with the fix disabled"
    );
}

pub fn demo_not_in() {
    println!(
        "--- 2. NOT IN with NULL: SELECT * FROM R WHERE b NOT IN (SELECT d FROM S WHERE c = R.a) ---"
    );
    let db = Db {
        t: [
            rows(&[[Some(1), Some(1)], [Some(2), Some(2)]]),
            rows(&[[Some(1), None]]),
        ],
    };
    let naive = naive_plan(Shape::NotIn, &eq_body());
    let good = unnested(&naive, true);
    show("unnested plan (BOOL_AND over b <> d, count-fixed)", &good);
    let (n, _) = run(&naive, &db);
    let (g, _) = run(&good, &db);
    // The tempting rewrite NOT EXISTS (... AND d = b) is NOT equivalent: it keeps (1,1) because UNKNOWN became TRUE.
    let wrong_body = Body {
        corr: And(vec![
            cmp(Op::Eq, col(0), outer(0)),
            cmp(Op::Eq, col(1), outer(1)),
        ]),
        ..eq_body()
    };
    let (w, _) = run(
        &unnested(&naive_plan(Shape::NotExists, &wrong_body), true),
        &db,
    );
    println!(
        "  NOT IN (3VL, naive)      -> {n:?}\n  NOT IN (unnested)        -> {g:?}\n  NOT EXISTS rewrite (bad) -> {w:?}  <- keeps (1,1): NULL made the predicate UNKNOWN, not TRUE\n"
    );
    assert_eq!(
        n,
        rows(&[[Some(2), Some(2)]]),
        "row (1,1): 1 NOT IN {{NULL}} is UNKNOWN; row (2,2): NOT IN (empty) is TRUE"
    );
    assert_eq!(g, n);
    assert_ne!(w, n);
    // IN over empty / NULL-only sets
    let (i, _) = run(&unnested(&naive_plan(Shape::In, &eq_body()), true), &db);
    assert!(
        i.is_empty(),
        "b IN {{NULL}} is UNKNOWN and b IN (empty) is FALSE"
    );
}

pub fn demo_exists_and_lateral() {
    println!(
        "--- 3. EXISTS -> semi join on the distinct domain; LATERAL with an inequality correlation ---"
    );
    let db = Db {
        t: [
            rows(&[[Some(1), Some(1)], [Some(1), Some(1)], [Some(2), Some(0)]]),
            rows(&[[Some(1), Some(7)], [Some(0), Some(3)]]),
        ],
    };
    let ex = naive_plan(Shape::Exists, &eq_body());
    show("naive EXISTS", &ex);
    show(
        "unnested EXISTS (the domain D deduplicates the duplicate outer rows)",
        &unnested(&ex, true),
    );
    let lat_body = Body {
        corr: cmp(Op::Lt, col(0), outer(0)),
        ..eq_body()
    };
    let lat = naive_plan(Shape::LeftLateral, &lat_body);
    let (n, _) = run(&lat, &db);
    let (u, _) = run(&unnested(&lat, true), &db);
    println!("  LEFT LATERAL (c < R.a): {u:?}\n");
    assert_eq!(n, u);
}
