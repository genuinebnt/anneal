//! The checks. `cargo test` runs each one as a test (`tests/checks.rs`), and the demo binary runs them all and prints
//! what they found. Each panics with a clear message when something is wrong.

use crate::corpus::{Rng, SCHEMA, SCRIPT, gen_db, gen_db_nonempty, gen_query};
use crate::engine::{Bug, Db, Engine};
use crate::fuzz::campaign;
use crate::oracles::{ORACLES, Oracle, fails};
use crate::parser::parse;
use crate::reduce::{reduce, rows_in};
use crate::runner::{complete, render, run_script};
use crate::sql::{Coverage, Expr, Op, Select, Stmt, apply};

/// How many random queries [`parser`] prints and parses back.
pub const PARSER_QUERIES: usize = 3000;

/// Printing a random query and parsing it back gives the same query; precedence is as in SQL.
pub fn parser() {
    let mut r = Rng::new(0x9A85E);
    for _ in 0..PARSER_QUERIES {
        let q = gen_query(&mut r);
        match parse(&q.sql()) {
            Ok(Stmt::Select(back)) => assert_eq!(back, q, "print/parse round trip: {}", q.sql()),
            other => panic!("{} -> {other:?}", q.sql()),
        }
    }
    // precedence: NOT binds looser than comparison, AND tighter than OR
    let Ok(Stmt::Select(q)) =
        parse("SELECT * FROM t WHERE NOT t.a = 1 AND t.b IS NOT NULL OR t.a < 2")
    else {
        panic!()
    };
    assert_eq!(
        q.filter.unwrap().sql(),
        "(((NOT (t.a = 1)) AND (NOT (t.b IS NULL))) OR (t.a < 2))"
    );
}
/// What [`scripts`] found in the generated corpus.
#[derive(Debug, Clone)]
pub struct Scripts {
    /// Results in the corpus long enough to be stored as a hash.
    pub hashed: usize,
    /// For each injected bug: its name and how many corpus records it fails.
    pub caught: Vec<(String, usize)>,
}

/// The hand-written script passes on both engines, planted script errors are reported by line, and a corpus written
/// by the reference engine catches both injected bugs.
pub fn scripts() -> Scripts {
    for engine in [Engine::Reference, Engine::Optimised(Bug::None)] {
        let rep = run_script(SCRIPT, engine);
        assert!(rep.failures.is_empty(), "{engine:?}: {:?}", rep.failures);
        assert_eq!((rep.passed, rep.skipped), (17, 1), "{engine:?}");
    }
    // the runner itself must be able to FAIL: wrong value, wrong error text, label mismatch, wrong column count
    let broken = "statement ok\nCREATE TABLE t(a)\n\nstatement ok\nINSERT INTO t VALUES (2), (1)\n\nquery I nosort x\nSELECT * FROM t\n----\n1\n2\n\n\
statement error disk full\nSELECT * FROM nope\n\nquery I rowsort x\nSELECT * FROM t\n----\n1\n2\n\nquery II nosort\nSELECT * FROM t\n----\n2\n1\n";
    let rep = run_script(broken, Engine::Reference);
    assert_eq!(
        rep.failures.iter().map(|f| f.0).collect::<Vec<_>>(),
        [7, 13, 16, 22],
        "{:?}",
        rep.failures
    );

    // completion mode + hash threshold: a corpus written by the reference engine, replayed on the system under test
    let mut r = Rng::new(0x10_61C);
    let db = gen_db_nonempty(&mut r);
    let mut setup = String::new();
    for (n, cols) in SCHEMA {
        setup += &format!("statement ok\nCREATE TABLE {n}({})\n\n", cols.join(", "));
        let rows: Vec<String> = db.tables[n]
            .rows
            .iter()
            .map(|row| {
                format!(
                    "({})",
                    row.iter()
                        .map(|v| Expr::Lit(*v).sql())
                        .collect::<Vec<_>>()
                        .join(", ")
                )
            })
            .collect();
        setup += &format!(
            "statement ok\nINSERT INTO {n} VALUES {}\n\n",
            rows.join(", ")
        );
    }
    let queries: Vec<Select> = (0..400).map(|_| gen_query(&mut r)).collect();
    let corpus = complete(&setup, &queries, &db, 8);
    let hashed = corpus.matches("values hashing to").count();
    assert!(hashed > 20, "the threshold should hash the larger results");
    assert!(
        run_script(&corpus, Engine::Optimised(Bug::None))
            .failures
            .is_empty()
    );
    let mut caught = Vec::new();
    for bug in [Bug::PushBelowLeftJoin, Bug::PushedNullIsTrue] {
        let n = run_script(&corpus, Engine::Optimised(bug)).failures.len();
        assert!(n > 0, "the generated corpus must catch {bug:?}");
        caught.push((format!("{bug:?}"), n));
    }
    Scripts { hashed, caught }
}
/// How many random queries [`correct_engine`] runs through every oracle.
pub const CORRECT_ENGINE_QUERIES: usize = 5000;

/// The engine without bugs passes every oracle on random queries (no false positives). Returns how many queries had
/// a non-empty result.
pub fn correct_engine() -> usize {
    let mut r = Rng::new(0xC0_44EC7);
    let (mut nonempty, mut cov) = (0, Coverage::new());
    for i in 0..CORRECT_ENGINE_QUERIES {
        let db = gen_db(&mut r);
        let q = gen_query(&mut r);
        for o in ORACLES {
            assert!(
                !fails(o, &db, &q, Bug::None, &mut cov),
                "false positive from {o:?} on query {i}: {} with {db:?}",
                q.sql()
            );
        }
        nonempty += !db
            .select(&q, Engine::Reference, &mut cov)
            .unwrap()
            .is_empty() as usize;
    }
    assert!(
        nonempty > 1000,
        "too many vacuous queries ({nonempty} non-empty): the generator is not testing much"
    );
    nonempty
}
/// One line of the reduction table: which oracle found which bug after how many queries, and how far the reducer
/// shrank the case.
#[derive(Debug, Clone)]
pub struct Reduction {
    pub bug: String,
    pub oracle: String,
    pub found_at: usize,
    pub rows_before: usize,
    pub rows_after: usize,
    pub pred_before: usize,
    pub pred_after: usize,
    /// For the differential oracle, the reduced case as text: the rows of both tables and the query.
    pub repro: Option<String>,
}

/// Every oracle finds every injected bug, and the reducer shrinks each case to a 1-minimal repro of at most two rows.
pub fn find_and_reduce() -> Vec<Reduction> {
    const BOUND: usize = 2000;
    let mut out = Vec::new();
    for bug in [Bug::PushBelowLeftJoin, Bug::PushedNullIsTrue] {
        for oracle in ORACLES {
            let mut r = Rng::new(0xB06 + oracle as u64);
            let found = (1..=BOUND).find_map(|n| {
                let (db, q) = (gen_db(&mut r), gen_query(&mut r));
                fails(oracle, &db, &q, bug, &mut Coverage::new()).then_some((n, db, q))
            });
            let (n, db, q) = found.unwrap_or_else(|| {
                panic!("{oracle:?} did not find {bug:?} within {BOUND} queries")
            });
            let failing = |db: &Db, q: &Select| fails(oracle, db, q, bug, &mut Coverage::new());
            let (sdb, sq) = reduce(db.clone(), q.clone(), &failing);
            assert!(failing(&sdb, &sq), "the reduced case must still fail");
            assert!(
                !fails(oracle, &sdb, &sq, Bug::None, &mut Coverage::new()),
                "and must pass without the bug"
            );
            let (before, after) = (
                q.filter.as_ref().unwrap().size(),
                sq.filter.as_ref().unwrap().size(),
            );
            let mut line = Reduction {
                bug: format!("{bug:?}"),
                oracle: format!("{oracle:?}"),
                found_at: n,
                rows_before: rows_in(&db),
                rows_after: rows_in(&sdb),
                pred_before: before,
                pred_after: after,
                repro: None,
            };
            assert!(
                rows_in(&sdb) <= 2,
                "repro should need at most 2 rows: {sdb:?}"
            );
            assert!(after <= 4, "repro predicate should be tiny: {}", sq.sql());
            // 1-minimality: deleting any single remaining row makes the failure disappear
            for (name, _) in SCHEMA {
                for k in 0..sdb.tables[name].rows.len() {
                    let mut c = sdb.clone();
                    c.tables.get_mut(name).unwrap().rows.remove(k);
                    assert!(!failing(&c, &sq));
                }
            }
            if oracle == Oracle::Differential {
                let rows = |n: &str| {
                    sdb.tables[n]
                        .rows
                        .iter()
                        .map(|r| render(std::slice::from_ref(r), "nosort").join(","))
                        .collect::<Vec<_>>()
                };
                line.repro = Some(format!("t={:?} u={:?}  {}", rows("t"), rows("u"), sq.sql()));
            }
            out.push(line);
        }
    }
    out
}
/// A bug in the SHARED evaluator is invisible to differential testing. Shown with the data, not a flag: both engines call
/// the same `apply`, so their agreement says nothing about whether `apply` implements SQL.
pub fn oracle_blind_spot() {
    assert_eq!(
        apply(Op::And, None, Some(0)),
        Some(0),
        "NULL AND FALSE = FALSE"
    );
    assert_eq!(apply(Op::Or, None, Some(1)), Some(1), "NULL OR TRUE = TRUE");
    assert_eq!(apply(Op::And, None, Some(1)), None);
    assert_eq!(apply(Op::Or, None, Some(0)), None);
}
/// Coverage-guided mutation reaches more features than the shallow generator. Returns (guided, unguided) feature
/// counts summed over five seeds.
pub fn coverage_guidance() -> (usize, usize) {
    let (mut g_total, mut u_total) = (0, 0);
    for seed in 1..=5u64 {
        let (g, corpus) = campaign(seed * 7919, 3000, true);
        let (u, _) = campaign(seed * 7919, 3000, false);
        assert!(
            corpus > 20 && corpus <= g.len(),
            "every corpus entry added at least one feature"
        );
        g_total += g.len();
        u_total += u.len();
    }
    assert!(
        g_total > u_total,
        "mutating coverage-increasing inputs should reach shapes the shallow generator cannot build"
    );
    (g_total, u_total)
}
