//! The checks. `cargo test` runs each one as a test (`tests/checks.rs`), and the demo binary runs them all and prints
//! what they found. Each panics with a clear message when something is wrong.

use std::fmt::Write as _;
use std::time::{Duration, Instant};

use crate::brute::brute_force;
use crate::corpus::{Rng, gen_db, random_query};
use crate::cost;
use crate::exec::{exec, naive, sorted};
use crate::memo::POp;
use crate::plan::Plan;
use crate::query::{NCOL, Query, Req, bits, close, col_id};
use crate::search::Optimizer;

fn check_plan_properties(p: &Plan, req: Req) {
    if let Some(c) = req {
        assert!(p.delivers(c), "plan does not deliver the required order");
    }
    if let POp::Sort { col } = p.op {
        assert!(
            !p.kids[0].delivers(col),
            "redundant Sort over an input that is already sorted"
        );
    }
    if let POp::Merge { lc, rc } = p.op {
        assert!(
            p.kids[0].delivers(lc) && p.kids[1].delivers(rc),
            "MergeJoin input order not guaranteed by the plan"
        );
    }
    // each child's own requirement was set by its parent; recurse with what the node needs
    for (i, k) in p.kids.iter().enumerate() {
        let need = match p.op {
            POp::Merge { lc, rc } => Some(if i == 0 { lc } else { rc }),
            POp::Filter { .. } => req,
            _ => None,
        };
        check_plan_properties(k, need);
    }
}

fn group_dump(o: &Optimizer, limit: usize) -> String {
    let mut s = String::new();
    for (i, g) in o.memo.groups.iter().enumerate().take(limit) {
        let tabs = bits(g.key.0)
            .map(|t| format!("t{t}"))
            .collect::<Vec<_>>()
            .join(",");
        let exprs = g
            .exprs
            .iter()
            .map(|e| o.memo.lop_text(e))
            .collect::<Vec<_>>()
            .join(" | ");
        let _ = writeln!(
            s,
            "  G{i:<2} {{{tabs}}} filters={:#b} rows={:<8.1} {exprs}",
            g.key.1, g.card
        );
    }
    s
}

/// How many random queries [`random_queries`] runs: the first 400 have 2 to 5 tables, the rest 6.
pub const RANDOM_QUERIES: usize = 440;

/// What [`random_queries`] counted.
#[derive(Debug, Clone)]
pub struct RandomQueries {
    /// Join trees the brute force enumerated over the queries with at most 5 tables.
    pub trees_total: usize,
    /// Physical expressions costed with pruning and without, and the tasks each search ran.
    pub costed_pruned: usize,
    pub costed_full: usize,
    pub tasks_pruned: usize,
    pub tasks_full: usize,
    /// MergeJoins and Sort enforcers in the chosen plans, and how many queries had an ORDER BY.
    pub merges: usize,
    pub sorts: usize,
    pub ordered: usize,
    /// Wall time of the whole run. Printed, never asserted.
    pub elapsed: Duration,
}

/// Checks (a), (c), (d), (e) and (f) on random queries in one pass: the optimum equals the brute force, pruning never
/// changes it, every rule fires once per expression, the plans deliver their orders, and executing them gives the
/// naive reference result.
pub fn random_queries() -> RandomQueries {
    let mut rng = Rng::new(0x00C0FFEE_CA5CADE5);
    let t0 = Instant::now();
    let (mut sum_pruned, mut sum_full, mut sum_tasks_p, mut sum_tasks_f) =
        (0usize, 0usize, 0usize, 0usize);
    let (mut trees_total, mut merges, mut sorts, mut ordered) = (0usize, 0usize, 0usize, 0usize);
    for qi in 0..RANDOM_QUERIES {
        let n = if qi < 400 {
            rng.range(2, 5) as usize
        } else {
            6
        };
        let q = random_query(&mut rng, n);
        let db = gen_db(&q, &mut rng);

        let mut with = Optimizer::new(&q, true);
        let plan = with.run();
        let mut without = Optimizer::new(&q, false);
        let plan_full = without.run();

        if n <= 5 {
            let (bf, trees) = brute_force(&q); // (a) brute force over every bushy tree
            assert!(
                close(plan.cost, bf),
                "q{qi}: memo cost {} != brute force {bf}",
                plan.cost
            );
            trees_total += trees;
        }
        assert!(
            close(plan.cost, plan_full.cost),
            "q{qi}: pruning changed the optimum"
        ); // (c)
        assert!(with.stats.costed <= without.stats.costed);
        sum_pruned += with.stats.costed;
        sum_full += without.stats.costed;
        sum_tasks_p += with.stats.tasks;
        sum_tasks_f += without.stats.tasks;
        assert!(
            with.applied.values().all(|&c| c == 1),
            "a rule fired twice on one expression"
        ); // (d)
        assert_eq!(with.stats.rule_fires, with.applied.len());
        assert_eq!(
            with.memo.groups.len(),
            without.memo.groups.len(),
            "exploration must not depend on pruning"
        );

        check_plan_properties(&plan, q.order); // (f) no redundant sorts, orders delivered
        merges += plan.count(&|o| matches!(o, POp::Merge { .. }));
        sorts += plan.count(&|o| matches!(o, POp::Sort { .. }));
        ordered += usize::from(q.order.is_some());

        let reference = sorted(naive(&q, &db)); // (e) execute and compare with the unoptimised plan
        let got = exec(&plan, &q, &db);
        if let Some(c) = q.order {
            assert!(
                got.windows(2).all(|w| w[0][c] <= w[1][c]),
                "result not ordered"
            );
        }
        assert_eq!(
            sorted(got),
            reference,
            "q{qi}: optimised plan returns different rows"
        );
        assert_eq!(sorted(exec(&plan_full, &q, &db)), reference);
    }
    let elapsed = t0.elapsed();
    assert!(
        sum_pruned < sum_full,
        "branch-and-bound must prune something"
    );
    assert!(merges > 0 && sorts > 0);
    RandomQueries {
        trees_total,
        costed_pruned: sum_pruned,
        costed_full: sum_full,
        tasks_pruned: sum_tasks_p,
        tasks_full: sum_tasks_f,
        merges,
        sorts,
        ordered,
        elapsed,
    }
}

/// What [`demo`] shows: the EXPLAIN of a four-table query, its search counters, and the memo of a 3-clique.
#[derive(Debug, Clone)]
pub struct Demo {
    pub explain: String,
    pub groups: usize,
    pub exprs: usize,
    pub tasks: usize,
    pub rule_fires: usize,
    pub costed: usize,
    pub pruned: usize,
    /// Wall time of the search. Printed, never asserted.
    pub elapsed: Duration,
    pub clique_memo: String,
}

/// Optimises the demo query (four tables, two filters, ORDER BY t1.c0) and a 3-clique, for the binary to print.
pub fn demo() -> Demo {
    // four tables; filters on t0 (indexed column) and t3; ORDER BY t1.c0
    let q = Query::new(
        vec![2000.0, 500.0, 20_000.0, 80.0],
        vec![[1000, 50, 50], [500, 40, 40], [1000, 100, 10], [80, 8, 8]],
        &[(0, 1, 1, 1), (1, 0, 2, 0), (2, 1, 3, 1)],
        &[(0, 0, 10, 40), (3, 2, 1, 2)],
        Some(col_id(1, 0)),
    );
    let mut o = Optimizer::new(&q, true);
    let t0 = Instant::now();
    let plan = o.run();
    let mut s = String::new();
    plan.explain(&q, 1, &mut s);
    let elapsed = t0.elapsed();
    let (groups, exprs) = (
        o.memo.groups.len(),
        o.memo.groups.iter().map(|g| g.exprs.len()).sum::<usize>(),
    );

    let q3 = Query::shaped(3, true, 100.0);
    let mut o3 = Optimizer::new(&q3, true);
    o3.run();
    Demo {
        explain: s,
        groups,
        exprs,
        tasks: o.stats.tasks,
        rule_fires: o.stats.rule_fires,
        costed: o.stats.costed,
        pruned: o.stats.pruned,
        elapsed,
        clique_memo: group_dump(&o3, 12),
    }
}

/// One row of the memo-size table for an n-way join.
#[derive(Debug, Clone, Copy)]
pub struct CountRow {
    pub n: usize,
    pub clique_groups: usize,
    pub chain_groups: usize,
    pub clique_exprs: usize,
    /// Physical expressions costed on the clique, with pruning and without.
    pub costed_pruned: usize,
    pub costed_full: usize,
}

/// Check (b): a clique on n tables has 2^n - 1 groups, a chain n(n+1)/2; the brute-force tree counts match the
/// closed forms.
pub fn counts_and_closed_forms() -> Vec<CountRow> {
    let mut rows = Vec::new();
    for n in 2..=7usize {
        let (qc, qp) = (
            Query::shaped(n, true, 100.0),
            Query::shaped(n, false, 100.0),
        );
        let (mut oc, mut op) = (Optimizer::new(&qc, true), Optimizer::new(&qp, true));
        oc.run();
        op.run();
        let mut of = Optimizer::new(&qc, false);
        of.run();
        let exprs: usize = oc.memo.groups.iter().map(|g| g.exprs.len()).sum();
        rows.push(CountRow {
            n,
            clique_groups: oc.memo.groups.len(),
            chain_groups: op.memo.groups.len(),
            clique_exprs: exprs,
            costed_pruned: oc.stats.costed,
            costed_full: of.stats.costed,
        });
        assert_eq!(
            oc.memo.groups.len(),
            (1 << n) - 1,
            "clique: one group per non-empty subset"
        );
        assert_eq!(
            op.memo.groups.len(),
            n * (n + 1) / 2,
            "chain: one group per connected interval"
        );
        assert!(oc.stats.costed <= of.stats.costed);
        assert!(oc.applied.values().all(|&c| c == 1));
    }
    // tree counts: ordered bushy trees of a clique = (2n-2)!/(n-1)!, of a chain = 2^(n-1) * Catalan(n-1)
    for (n, clique, expect) in [
        (3usize, true, 12usize),
        (4, true, 120),
        (5, true, 1680),
        (4, false, 40),
        (5, false, 224),
    ] {
        let (_, trees) = brute_force(&Query::shaped(n, clique, 100.0));
        assert_eq!(trees, expect, "tree count n={n} clique={clique}");
    }
    rows
}

/// What [`interesting_orders`] found: the EXPLAIN for each ORDER BY, and the cost with and without the enforcer.
#[derive(Debug, Clone)]
pub struct InterestingOrders {
    /// (label, EXPLAIN text) for no order, an indexed order and an order no index delivers.
    pub plans: Vec<(&'static str, String)>,
    pub cost_unordered: f64,
    pub cost_c1: f64,
    pub out_rows: f64,
}

/// Check (f): two index-scanned inputs feed a MergeJoin with no Sort when the order is satisfied, and the Sort
/// enforcer appears, at exactly its price, when no index delivers the order.
pub fn interesting_orders() -> InterestingOrders {
    let mut plans = Vec::new();
    let mk = |order: Req| {
        Query::new(
            vec![10_000.0; 2],
            vec![[10_000; NCOL]; 2],
            &[(0, 0, 1, 0)],
            &[],
            order,
        )
    };
    for (label, order) in [
        ("no ORDER BY", None),
        ("ORDER BY t0.c0 (indexed)", Some(col_id(0, 0))),
        ("ORDER BY t0.c1 (not indexed)", Some(col_id(0, 1))),
    ] {
        let q = mk(order);
        let plan = Optimizer::new(&q, true).run();
        let mut s = String::new();
        plan.explain(&q, 1, &mut s);
        plans.push((label, s));
        check_plan_properties(&plan, order);
        let (bf, _) = brute_force(&q);
        assert!(close(plan.cost, bf));
        let sorts = plan.count(&|o| matches!(o, POp::Sort { .. }));
        match order {
            Some(c) if c == col_id(0, 1) => {
                assert_eq!(sorts, 1, "no index delivers c1: the enforcer is required");
                assert!(matches!(plan.op, POp::Sort { .. }));
            }
            _ => {
                assert_eq!(
                    sorts, 0,
                    "both inputs come sorted from the indexes: the MergeJoin needs no Sort at all"
                );
                assert!(matches!(plan.op, POp::Merge { .. }));
                assert!(plan.kids.iter().all(|k| matches!(k.op, POp::Index { .. })));
            }
        }
    }
    // the enforcer's price is exactly the difference between the two requirements
    let none = Optimizer::new(&mk(None), true).run().cost;
    let c1 = Optimizer::new(&mk(Some(col_id(0, 1))), true).run().cost;
    let out_rows = 10_000.0 * 10_000.0 / 10_000.0;
    assert!(
        close(c1 - none, cost::sort(out_rows)),
        "enforcer cost mismatch"
    );
    InterestingOrders {
        plans,
        cost_unordered: none,
        cost_c1: c1,
        out_rows,
    }
}
