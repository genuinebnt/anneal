//! Shape 1: differential testing. Same table, same query, two engines: any difference is a bug in one of them.
use dbtest_execution::{gen_sql::{Gen, load}, run_sqlite, run_tiny, same_bag};
use rusqlite::Connection;
use tiny_sql_engine::Database;

fn setup(seed: u64) -> (Gen, Database, Connection) {
    let mut g = Gen::new(seed);
    let (mut db, c) = (Database::default(), Connection::open_in_memory().unwrap());
    let (create, inserts) = g.table(30);
    load(&mut db, &c, &create, &inserts);
    (g, db, c)
}

#[test]
fn filters_agree_with_sqlite_on_random_predicates() {
    let mut compared = 0;
    for seed in 0..40 {
        let (mut g, mut db, c) = setup(seed);
        for _ in 0..40 {
            let sql = format!("SELECT id, a, b, s FROM t WHERE {}", g.pred(3));
            let (x, y) = (run_tiny(&mut db, &sql), run_sqlite(&c, &sql));
            match (x, y) {
                (Ok(x), Ok(y)) => {
                    assert!(same_bag(&x, &y), "seed {seed}: {sql}\n tiny:   {x:?}\n sqlite: {y:?}");
                    compared += 1;
                }
                (x, y) => panic!("seed {seed}: {sql}\n tiny: {x:?}\n sqlite: {y:?}"),
            }
        }
    }
    assert_eq!(compared, 1600);
}

#[test]
fn grouped_aggregates_agree_with_sqlite() {
    for seed in 100..130 {
        let (mut g, mut db, c) = setup(seed);
        for _ in 0..15 {
            let sql = format!("SELECT s, COUNT(*), COUNT(a), SUM(a), MIN(b), MAX(a) FROM t WHERE {} GROUP BY s", g.pred(2));
            let (x, y) = (run_tiny(&mut db, &sql).unwrap(), run_sqlite(&c, &sql).unwrap());
            assert!(same_bag(&x, &y), "seed {seed}: {sql}\n tiny:   {x:?}\n sqlite: {y:?}");
        }
    }
}

#[test]
fn order_by_limit_agree_on_the_sort_key() {
    // Ties may come out in any order, so compare only what the query promises: the sequence of sort keys.
    for seed in 200..230 {
        let (mut g, mut db, c) = setup(seed);
        for dir in ["ASC", "DESC"] {
            let k = g.rng.range(1, 12);
            let sql = format!("SELECT a FROM t WHERE {} ORDER BY a {dir} LIMIT {k}", g.pred(2));
            let (x, y) = (run_tiny(&mut db, &sql).unwrap(), run_sqlite(&c, &sql).unwrap());
            assert_eq!(x, y, "seed {seed}: {sql} (NULL placement or limit differs)");
        }
    }
}

#[test]
fn arithmetic_agrees_where_it_is_defined() {
    for seed in 300..320 {
        let (mut g, mut db, c) = setup(seed);
        for _ in 0..20 {
            let sql = format!("SELECT id, {} FROM t", g.int_expr(3));
            let (x, y) = (run_tiny(&mut db, &sql).unwrap(), run_sqlite(&c, &sql).unwrap());
            assert!(same_bag(&x, &y), "seed {seed}: {sql}");
        }
    }
}

/// Where two engines disagree on purpose. A differential test is only as good as its list of known differences: write each one
/// down as a test, so that a NEW difference is a failure and an old one is documentation.
#[test]
fn known_divergences_are_pinned() {
    let (_g, mut db, c) = setup(1);
    // division by zero: SQLite returns NULL, this engine reports a runtime error (and says so in its header comment)
    assert_eq!(run_sqlite(&c, "SELECT 1 / 0").unwrap(), vec![vec![dbtest_execution::Cell::Null]]);
    assert!(run_tiny(&mut db, "SELECT 1 / 0 FROM t LIMIT 1").is_err());
    // type strictness: SQLite coerces, this engine refuses (static types)
    assert!(run_sqlite(&c, "SELECT id FROM t WHERE s = 1").is_ok());
    assert!(run_tiny(&mut db, "SELECT id FROM t WHERE s = 1").is_err());
}
