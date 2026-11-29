//! The checks and the measurements. The demo binary runs them all and prints what they return; `cargo test` runs each
//! one as a test (`tests/checks.rs`). Each check panics with the old message when something is wrong, and returns the
//! counts the report prints. Counters (`Stats`) measure the DESIGN: calls through a vtable or a boxed closure, and
//! interpreter `match` dispatches. They are counted only in the `COUNT = true` instantiation of each engine, so the timed
//! runs carry none. Timings are printed, never asserted.

use std::hint::black_box;
use std::time::Instant;

use crate::bytecode::{bc_compile, bc_run, bc_verify};
use crate::closures::run_closure;
use crate::codegen::{check_source, codegen_rust};
use crate::corpus::{bench_db, filter_query, gen_case, hand_filter, join_query};
use crate::optimizer::{OPT, OptFlags, fold, optimize};
use crate::oracle::oracle;
use crate::plan::{
    BinOp, Expr, FALSE, Plan, Query, TRUE, V, and3, apply, bin, count_ops, not3, or3, split,
};
use crate::runtime::{Stats, sorted};
use crate::vectorized::run_vectorized;
use crate::volcano::run_volcano;

/// What [`differential`] saw: how many random queries, and how many of them had each feature.
#[derive(Debug, Clone, Copy)]
pub struct Differential {
    pub cases: u64,
    pub with_join: u32,
    pub with_agg: u32,
    pub nonempty: u32,
    pub folded: u32,
}

/// What [`mutation_checks`] saw: the injected unsound fold was caught, and every broken source was rejected.
#[derive(Debug, Clone, Copy)]
pub struct Mutation {
    pub tried: u64,
    pub caught: usize,
    pub first_seed: u64,
    pub broken_sources_rejected: usize,
}

/// Conjunct evaluations and expression nodes, with the predicate as written and as the optimiser ordered it.
#[derive(Debug, Clone, Copy)]
pub struct PredicateOrder {
    pub evals_written: u64,
    pub evals_ordered: u64,
    pub nodes_written: u64,
    pub nodes_ordered: u64,
}

/// Dispatches per scanned fact row for one benchmark query: (engine, indirect calls, interpreter switches).
#[derive(Debug, Clone)]
pub struct Dispatch {
    pub name: &'static str,
    pub rows: Vec<(&'static str, (f64, f64))>,
}

/// Best-of-3 throughput for one benchmark query: (engine, million rows per second).
#[derive(Debug, Clone)]
pub struct Throughput {
    pub name: &'static str,
    pub speeds: Vec<(&'static str, f64)>,
}

/// The number of fact rows [`dispatch_table`] scans.
pub const DISPATCH_ROWS: usize = 100_000;
/// The number of fact rows the demo times.
pub const THROUGHPUT_ROWS: usize = 1_000_000;

pub fn semantics_checks() {
    let (t, f, n) = (TRUE, FALSE, None::<i64>);
    for (a, b, and, or) in [
        (t, t, t, t),
        (t, f, f, t),
        (t, n, n, t),
        (f, f, f, f),
        (f, n, f, n),
        (n, n, n, n),
    ] {
        assert_eq!(
            (and3(a, b), and3(b, a), or3(a, b), or3(b, a)),
            (and, and, or, or)
        );
    }
    assert_eq!((not3(t), not3(f), not3(n)), (f, t, n));
    assert_eq!(apply(BinOp::Eq, n, n), n, "NULL = NULL is not TRUE");
    assert_eq!(apply(BinOp::Mod, Some(7), Some(0)), n);
    // folding
    let x = Expr::Col(0);
    let times0 = bin(BinOp::Mul, x.clone(), Expr::Lit(Some(0)));
    assert_eq!(fold(&times0, false), times0, "x*0 must not fold");
    assert_eq!(fold(&times0, true), Expr::Lit(Some(0)));
    let k = bin(
        BinOp::Add,
        bin(BinOp::Mul, Expr::Lit(Some(6)), Expr::Lit(Some(7))),
        x.clone(),
    );
    assert_eq!(
        fold(&k, false),
        bin(BinOp::Add, Expr::Lit(Some(42)), x.clone())
    );
    let p = bin(BinOp::Lt, x.clone(), Expr::Lit(Some(3)));
    assert_eq!(
        fold(&bin(BinOp::And, p.clone(), Expr::Lit(f)), false),
        Expr::Lit(f)
    );
    assert_eq!(fold(&bin(BinOp::And, p.clone(), Expr::Lit(t)), false), p);
    assert_eq!(
        fold(&bin(BinOp::And, p.clone(), Expr::Lit(n)), false),
        bin(BinOp::And, p, Expr::Lit(n)),
        "x AND NULL is not NULL: it can be FALSE"
    );
}

pub fn differential(cases: u64) -> Differential {
    let (mut with_join, mut with_agg, mut nonempty, mut folded) = (0, 0, 0, 0);
    let mut s = Stats::default();
    for seed in 1..=cases {
        let (db, q) = gen_case(seed);
        let want = oracle(&q, &db);
        let o = optimize(&q, &db, OPT);
        folded += (format!("{o:?}") != format!("{q:?}")) as u32;
        let batch = [1, 3, 64, 1024][(seed % 4) as usize];
        let bc = bc_compile(&o, &db);
        bc_verify(&bc);
        for (name, got) in [
            (
                "volcano, unoptimised plan",
                run_volcano::<false>(&q, &db, &mut s),
            ),
            ("volcano", run_volcano::<false>(&o, &db, &mut s)),
            (
                "vectorized",
                run_vectorized::<false>(&o, &db, batch, &mut s),
            ),
            ("closures", run_closure::<false>(&o, &db, true, &mut s)),
            (
                "closures, unfused",
                run_closure::<false>(&o, &db, false, &mut s),
            ),
            ("bytecode", bc_run::<false>(&bc, &o, &db, &mut s)),
            (
                "bytecode, unoptimised plan",
                bc_run::<false>(&bc_compile(&q, &db), &q, &db, &mut s),
            ),
        ] {
            assert_eq!(
                sorted(got),
                want,
                "seed {seed}: {name} differs from the oracle\n{q:#?}"
            );
        }
        for plan in [&q, &o] {
            let src = codegen_rust(plan, &db);
            check_source(&src, plan).unwrap_or_else(|e| panic!("seed {seed}: {e}\n{src}"));
        }
        with_join += (count_ops(&q.plan).1 > 0) as u32;
        with_agg += q.agg.is_some() as u32;
        nonempty += (!want.is_empty()) as u32;
    }
    assert!(
        with_join > cases as u32 / 4
            && with_agg > cases as u32 / 4
            && nonempty > cases as u32 / 2
            && folded > 0
    );
    Differential {
        cases,
        with_join,
        with_agg,
        nonempty,
        folded,
    }
}

/// Non-vacuity: the harness must notice a wrong rewrite, and the source checker must notice broken code.
pub fn mutation_checks() -> Mutation {
    let mut caught = vec![];
    for seed in 1..=3000 {
        let (db, q) = gen_case(seed);
        let bad = optimize(
            &q,
            &db,
            OptFlags {
                reorder: true,
                unsound_fold: true,
            },
        );
        if sorted(run_closure::<false>(&bad, &db, true, &mut Stats::default())) != oracle(&q, &db) {
            caught.push(seed);
        }
    }
    assert!(
        !caught.is_empty(),
        "the unsound x*0 -> 0 fold was never detected"
    );

    let (db, q) = join_query(1000);
    let good = codegen_rust(&q, &db);
    check_source(&good, &q).unwrap();
    let probe_first = {
        let mut l: Vec<&str> = good.lines().collect();
        let ins = l.iter().position(|x| x.contains(".entry(")).unwrap();
        l.remove(ins);
        l.join("\n")
    };
    let broken = [
        good.replacen("let v0 ", "let v999 ", 1),
        good.trim_end().trim_end_matches('}').to_string(),
        probe_first,
    ];
    for (i, b) in broken.iter().enumerate() {
        assert!(
            check_source(b, &q).is_err(),
            "structural checker accepted broken source #{i}"
        );
    }
    Mutation {
        tried: 3000,
        caught: caught.len(),
        first_seed: caught[0],
        broken_sources_rejected: broken.len(),
    }
}

pub fn dispatch_table() -> Vec<Dispatch> {
    let mut tables = Vec::new();
    for (name, (db, q)) in [
        ("filter + aggregate", filter_query(DISPATCH_ROWS)),
        ("hash join + aggregate", join_query(DISPATCH_ROWS)),
    ] {
        let q = optimize(&q, &db, OPT);
        let count = |f: &dyn Fn(&mut Stats) -> Vec<Vec<V>>| {
            let mut s = Stats::default();
            black_box(f(&mut s));
            (
                s.indirect as f64 / DISPATCH_ROWS as f64,
                s.switch as f64 / DISPATCH_ROWS as f64,
            )
        };
        let bc = bc_compile(&q, &db);
        let rows = [
            ("volcano", count(&|s| run_volcano::<true>(&q, &db, s))),
            (
                "vectorized (1024)",
                count(&|s| run_vectorized::<true>(&q, &db, 1024, s)),
            ),
            (
                "closures, unfused",
                count(&|s| run_closure::<true>(&q, &db, false, s)),
            ),
            (
                "closures, fused col-op-const",
                count(&|s| run_closure::<true>(&q, &db, true, s)),
            ),
            (
                "register bytecode",
                count(&|s| bc_run::<true>(&bc, &q, &db, s)),
            ),
        ];
        let get = |k: usize| rows[k].1;
        assert!(
            get(1).0 + get(1).1 < 0.1,
            "vectorized dispatch is amortised over the batch"
        );
        assert!(get(3).0 < get(2).0, "superinstructions remove calls");
        assert!(get(0).0 + get(0).1 > 5.0 && get(4).0 == 0.0 && get(4).1 > 1.0);
        tables.push(Dispatch {
            name,
            rows: rows.to_vec(),
        });
    }
    tables
}

pub fn predicate_order() -> PredicateOrder {
    use BinOp::*;
    let db = bench_db(100_000);
    let (c, k) = (Expr::Col, |x| Expr::Lit(Some(x)));
    // written worst-first: an expensive test that passes nearly everything before a cheap one that rejects 97%
    let costly = bin(
        Ne,
        bin(Mod, bin(Add, bin(Mul, c(0), c(1)), c(2)), k(97)),
        k(5),
    );
    let selective = bin(Lt, c(1), k(30));
    let q = Query {
        plan: Plan::Filter(Box::new(Plan::Scan(0)), bin(And, costly, selective.clone())),
        agg: None,
    };
    let work = |q: &Query| {
        let mut s = Stats::default();
        let out = sorted(run_volcano::<true>(q, &db, &mut s));
        (out, s.pred_evals, s.switch)
    };
    let written = work(&optimize(
        &q,
        &db,
        OptFlags {
            reorder: false,
            unsound_fold: false,
        },
    ));
    let ordered = optimize(&q, &db, OPT);
    let Plan::Filter(_, e) = &ordered.plan else {
        unreachable!()
    };
    assert_eq!(
        split(e)[0],
        selective,
        "the cheap selective conjunct must run first"
    );
    let new = work(&ordered);
    assert_eq!(written.0, new.0);
    assert!(new.2 * 2 < written.2);
    PredicateOrder {
        evals_written: written.1,
        evals_ordered: new.1,
        nodes_written: written.2,
        nodes_ordered: new.2,
    }
}

pub fn throughput(rows: usize) -> Vec<Throughput> {
    let mut out = Vec::new();
    for (name, (db, q), hand) in [
        ("filter + aggregate", filter_query(rows), true),
        ("hash join + aggregate", join_query(rows), false),
    ] {
        let q = optimize(&q, &db, OPT);
        let bc = bc_compile(&q, &db);
        let mut reference: Option<Vec<Vec<V>>> = None;
        let mut speeds = Vec::new();
        let mut time = |label: &'static str, f: &dyn Fn() -> Vec<Vec<V>>| {
            let mut best = f64::MAX;
            for _ in 0..3 {
                let t = Instant::now();
                let r = sorted(black_box(f()));
                best = best.min(t.elapsed().as_secs_f64());
                assert_eq!(
                    &r,
                    reference.get_or_insert(r.clone()),
                    "{label} disagrees on the benchmark query"
                );
            }
            speeds.push((label, rows as f64 / best / 1e6));
        };
        let s = || Stats::default();
        time("volcano", &|| run_volcano::<false>(&q, &db, &mut s()));
        time("vectorized (1024)", &|| {
            run_vectorized::<false>(&q, &db, 1024, &mut s())
        });
        time("closures, unfused", &|| {
            run_closure::<false>(&q, &db, false, &mut s())
        });
        time("closures, fused", &|| {
            run_closure::<false>(&q, &db, true, &mut s())
        });
        time("register bytecode", &|| {
            bc_run::<false>(&bc, &q, &db, &mut s())
        });
        if hand {
            time("hand-written native loop", &|| hand_filter(&db));
        }
        out.push(Throughput { name, speeds });
    }
    out
}
