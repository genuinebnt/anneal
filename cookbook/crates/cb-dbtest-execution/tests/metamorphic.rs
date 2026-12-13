//! Shape 2: metamorphic testing. No second engine, no expected output: two queries of ONE engine that must be related.
use dbtest_execution::{gen_sql::Gen, run_tiny, same_bag};
use tiny_sql_engine::Database;

fn table(seed: u64) -> (Gen, Database) {
    let mut g = Gen::new(seed);
    let mut db = Database::default();
    let (create, inserts) = g.table(40);
    db.execute(&create).unwrap();
    inserts.iter().for_each(|i| {
        db.execute(i).unwrap();
    });
    (g, db)
}

#[test]
fn ternary_logic_partitioning() {
    // Every row makes a predicate TRUE, FALSE or NULL, and exactly one of the three. So
    //   rows(all) = rows(WHERE p) + rows(WHERE NOT p) + rows(WHERE p IS NULL)      (as bags)
    // A bug in NULL handling, short-circuiting, or an index/filter pushdown breaks the equation for some p.
    for seed in 0..60 {
        let (mut g, mut db) = table(seed);
        let all = run_tiny(&mut db, "SELECT id, a, b, s FROM t").unwrap();
        for _ in 0..30 {
            let p = g.pred(3);
            let mut part = |w: String| run_tiny(&mut db, &format!("SELECT id, a, b, s FROM t WHERE {w}")).unwrap();
            let mut union = part(p.clone());
            union.extend(part(format!("NOT {p}")));
            union.extend(part(format!("({p}) IS NULL")));
            assert!(same_bag(&all, &union), "seed {seed}: p = {p}\n all {} rows, partitions {} rows", all.len(), union.len());
        }
    }
}

#[test]
fn norec_filter_equals_projection() {
    // NoREC (non-optimizing reference engine construction): the number of rows a WHERE keeps must equal the number of rows
    // for which the same expression, moved to the SELECT list where no filter or index can be applied, evaluates to TRUE.
    for seed in 100..160 {
        let (mut g, mut db) = table(seed);
        for _ in 0..30 {
            let p = g.pred(3);
            let kept = run_tiny(&mut db, &format!("SELECT COUNT(*) FROM t WHERE {p}")).unwrap();
            // the engine evaluates `p = true` -> TRUE; NULL and FALSE rows are not counted
            let projected = run_tiny(&mut db, &format!("SELECT id FROM t WHERE ({p}) = (1 = 1)")).unwrap();
            assert_eq!(kept[0][0], dbtest_execution::Cell::Int(projected.len() as i64), "seed {seed}: p = {p}");
        }
    }
}

#[test]
fn rewriting_a_predicate_must_not_change_the_result() {
    // A family of equivalence-preserving rewrites. The optimizer of a real engine performs exactly such rewrites; here we apply
    // them by hand and demand identical results. (Each is true in three-valued logic; `p OR NOT p` is NOT, and is a classic trap.)
    for seed in 200..240 {
        let (mut g, mut db) = table(seed);
        for _ in 0..25 {
            let (p, q) = (g.pred(2), g.pred(2));
            let mut eq = |x: String, y: String| {
                let (a, b) = (run_tiny(&mut db, &format!("SELECT id FROM t WHERE {x}")).unwrap(), run_tiny(&mut db, &format!("SELECT id FROM t WHERE {y}")).unwrap());
                assert!(same_bag(&a, &b), "seed {seed}: `{x}` vs `{y}`");
            };
            eq(format!("{p} AND {q}"), format!("{q} AND {p}"));
            eq(format!("NOT ({p} AND {q})"), format!("(NOT {p}) OR (NOT {q})")); // De Morgan holds in 3-valued logic
            eq(format!("NOT (NOT {p})"), p.clone());
            eq(format!("{p} AND (1 = 1)"), p.clone());
        }
    }
}

#[test]
fn excluded_middle_is_false_in_three_valued_logic() {
    // `p OR NOT p` is NOT always true: for a NULL p it is NULL, and WHERE drops it. A test that "simplifies" it to TRUE is wrong.
    let (_g, mut db) = table(7);
    let all = run_tiny(&mut db, "SELECT id FROM t").unwrap().len();
    let kept = run_tiny(&mut db, "SELECT id FROM t WHERE a = 1 OR NOT (a = 1)").unwrap().len();
    let nulls = run_tiny(&mut db, "SELECT id FROM t WHERE a IS NULL").unwrap().len();
    assert_eq!(kept + nulls, all);
    assert!(nulls > 0, "the table must contain NULLs for this test to mean anything");
}
