//! The checks. The demo binary runs them all and prints what they return; `cargo test` runs each one as a test
//! (`tests/checks.rs`). Each check panics with a clear message when something is wrong, and returns the counts the
//! report prints. Work is counted in rows the executor visits, so no number here depends on the machine.

use std::collections::{BTreeMap, HashSet};

use crate::corpus::{Rng, demos, gen_db, gen_select};
use crate::exec::run_sorted;
use crate::magic::{ancestors, dept_counts, magic_ancestors, reach_oracle};
use crate::qgm::{QBox, render};
use crate::scheduler::{BAD_RULES, RULES, rewrite};

/// How many rows each table of the fixed demo database holds: (|D|, |E|, |P|).
pub fn demo_database() -> (usize, usize, usize) {
    let db = gen_db(&mut Rng::new(7));
    (db.d.len(), db.e.len(), db.p.len())
}

/// One hand-written query, before and after rewriting, run on the fixed demo database.
#[derive(Debug, Clone)]
pub struct Demo {
    pub name: &'static str,
    /// Rows the query returns (the same before and after).
    pub rows: usize,
    pub work_before: u64,
    pub work_after: u64,
    /// Productive passes the scheduler made.
    pub passes: usize,
    /// How often each rule changed a box, by rule name (rules that never fired included, with 0).
    pub fired: Vec<(&'static str, usize)>,
    /// The EXPLAIN text of the query before and after.
    pub before: String,
    pub after: String,
}

/// Rewrite every demo query to a fixpoint and check that its result on the demo database does not change.
pub fn rewrite_demos() -> Vec<Demo> {
    let demo_db = gen_db(&mut Rng::new(7));
    let mut out = vec![];
    for (name, q) in demos() {
        let mut after = q.clone();
        let mut local = BTreeMap::new();
        let passes = rewrite(&mut after, &RULES, &mut local, 100).expect("demo reaches a fixpoint");
        let (r0, w0) = run_sorted(&demo_db, &q);
        let (r1, w1) = run_sorted(&demo_db, &after);
        assert_eq!(r0, r1, "demo '{name}' changed the result");
        out.push(Demo {
            name,
            rows: r0.len(),
            work_before: w0,
            work_after: w1,
            passes,
            fired: local.into_iter().collect(),
            before: render(&q),
            after: render(&after),
        });
    }
    out
}

/// What [`random_queries`] saw.
#[derive(Debug, Clone)]
pub struct RandomQueries {
    pub queries: usize,
    pub nonempty: usize,
    /// Queries whose EXPLAIN text the rules changed.
    pub changed: usize,
    pub work_before: u64,
    pub work_after: u64,
    /// Queries that did more work after rewriting.
    pub worse: usize,
    /// How often each rule changed a box, by rule name.
    pub fired: Vec<(&'static str, usize)>,
}

/// Two random query graphs on each of 500 random databases: rewriting must reach a fixpoint, keep the arity and
/// return the same row multiset.
pub fn random_queries() -> RandomQueries {
    let (mut total0, mut total1, mut nonempty, mut changed, mut worse) = (0u64, 0u64, 0, 0, 0);
    let mut fired: BTreeMap<&'static str, usize> = BTreeMap::new();
    for seed in 0..500u64 {
        let mut rng = Rng::new(1000 + seed);
        let db = gen_db(&mut rng);
        for _ in 0..2 {
            let mut ids = 1;
            let q = QBox::Select(gen_select(&mut rng, &mut ids, 2));
            let mut after = q.clone();
            let mut tr = BTreeMap::new();
            if rewrite(&mut after, &RULES, &mut tr, 200).is_err() {
                println!("{}\n{}\n{:?}", render(&q), render(&after), tr);
                panic!();
            }
            for (k, n) in tr {
                *fired.entry(k).or_default() += n;
            }
            assert_eq!(q.arity(), after.arity(), "rewrite changed the output arity");
            let (r0, w0) = run_sorted(&db, &q);
            let (r1, w1) = run_sorted(&db, &after);
            assert_eq!(
                r0,
                r1,
                "seed {seed}: rewrite changed the result\nBEFORE\n{}AFTER\n{}",
                render(&q),
                render(&after)
            );
            total0 += w0;
            total1 += w1;
            nonempty += usize::from(!r0.is_empty());
            changed += usize::from(render(&q) != render(&after));
            worse += usize::from(w1 > w0);
        }
    }
    let r = RandomQueries {
        queries: 1000,
        nonempty,
        changed,
        work_before: total0,
        work_after: total1,
        worse,
        fired: fired.into_iter().collect(),
    };
    assert!(r.nonempty >= 200, "generator is too often vacuous");
    assert!(
        r.changed >= 400,
        "rules should fire on most generated queries"
    );
    assert!(total1 <= total0, "rewriting must not increase total work");
    r
}

/// Every rule's firing count over the demos and the random queries, as (class, name, count), in rule order. Every
/// rule must fire somewhere.
pub fn rule_firings(demos: &[Demo], random: &RandomQueries) -> Vec<(usize, &'static str, usize)> {
    let mut fired: BTreeMap<&'static str, usize> = BTreeMap::new();
    for (k, n) in demos.iter().flat_map(|d| &d.fired).chain(&random.fired) {
        *fired.entry(k).or_default() += n;
    }
    RULES
        .iter()
        .map(|r| {
            let n = fired.get(r.name).copied().unwrap_or(0);
            assert!(n > 0, "rule {} never fired", r.name);
            (r.class, r.name, n)
        })
        .collect()
}

/// The deliberately oscillating rule set on the fourth demo query: returns the demo's name and the scheduler's
/// verdict, which must be an error.
pub fn termination_guard() -> (&'static str, Result<usize, String>) {
    let (name, mut q) = demos().into_iter().nth(3).unwrap();
    let verdict = rewrite(&mut q, &BAD_RULES, &mut BTreeMap::new(), 50);
    assert!(
        verdict.is_err(),
        "a rule set that never converges must trip the guard"
    );
    (name, verdict)
}

fn check_magic_on(edges: &[(usize, usize)], n: usize, s: usize) -> (u64, u64) {
    let (full, w_full) = ancestors(edges, n, &|_| true);
    let (am, magic, w_magic) = magic_ancestors(edges, n, s);
    let from_full: HashSet<usize> = full.iter().filter(|f| f.0 == s).map(|f| f.1).collect();
    let from_magic: HashSet<usize> = am.iter().filter(|f| f.0 == s).map(|f| f.1).collect();
    assert_eq!(
        from_full, from_magic,
        "magic answers differ from full evaluation"
    );
    assert_eq!(
        from_full,
        reach_oracle(edges, n, s),
        "evaluation differs from DFS oracle"
    );
    assert!(
        am.is_subset(&full),
        "magic must only derive facts the full program derives"
    );
    assert!(magic.contains(&s));
    (w_full, w_magic)
}

/// The sparse demo graph: a chain 0..39 (source 30 sees only 9 descendants) plus a dense component 40..59. Returns
/// (full closure work, magic-set work); the magic set must do less than a fifth of the work.
pub fn magic_sparse_demo() -> (u64, u64) {
    let mut edges: Vec<(usize, usize)> = (0..39).map(|i| (i, i + 1)).collect();
    let mut rng = Rng::new(99);
    for _ in 0..60 {
        edges.push((40 + rng.below(20), 40 + rng.below(20)));
    }
    let (w_full, w_magic) = check_magic_on(&edges, 60, 30);
    assert!(
        w_magic * 5 < w_full,
        "magic sets should avoid deriving facts unrelated to the source"
    );
    (w_full, w_magic)
}

/// 500 random graphs (cycles, self-loops, isolated sources): magic answers equal full evaluation and the DFS
/// oracle. Returns the summed (full work, magic work).
pub fn magic_random_graphs() -> (u64, u64) {
    let (mut sum_full, mut sum_magic) = (0u64, 0u64);
    for seed in 0..500u64 {
        let mut rng = Rng::new(5000 + seed);
        let n = 3 + rng.below(25);
        let edges: Vec<(usize, usize)> = (0..rng.below(2 * n + 1))
            .map(|_| (rng.below(n), rng.below(n)))
            .collect();
        let (wf, wm) = check_magic_on(&edges, n, rng.below(n));
        sum_full += wf;
        sum_magic += wm;
    }
    (sum_full, sum_magic)
}

/// What [`magic_count_view`] saw.
#[derive(Debug, Clone, Copy)]
pub struct CountView {
    /// Departments whose COUNT is 0: the COUNT-bug case, which must be kept.
    pub zeros: usize,
    pub rows_full: u64,
    pub rows_magic: u64,
}

/// The correlated COUNT view on 500 random databases: the magic-set version returns the same counts (empty groups
/// included) and touches no more rows.
pub fn magic_count_view() -> CountView {
    let (mut zeros, mut wf_sum, mut wm_sum) = (0, 0u64, 0u64);
    for seed in 0..500u64 {
        let mut rng = Rng::new(9000 + seed);
        let db = gen_db(&mut rng);
        let region = rng.below(6) as i64;
        let (full, wf) = dept_counts(&db, region, false);
        let (magic, wm) = dept_counts(&db, region, true);
        assert_eq!(full, magic, "magic group counts differ");
        zeros += full.iter().filter(|(_, c)| *c == 0).count();
        wf_sum += wf;
        wm_sum += wm;
    }
    assert!(zeros > 0, "the COUNT-bug case never occurred");
    assert!(wm_sum <= wf_sum);
    CountView {
        zeros,
        rows_full: wf_sum,
        rows_magic: wm_sum,
    }
}
