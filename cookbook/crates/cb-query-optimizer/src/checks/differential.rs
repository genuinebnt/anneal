//! The verification the demo's section 7 reports: (a) the DP finds the same cost as the brute-force oracle, (b) the
//! optimised, the rewritten and the naive plans return the same rows on random queries, with (c) the first rule batch
//! never raising the estimated cost, and (d) greedy is never cheaper than the DP on 10-table queries.

use std::collections::BTreeMap;

use crate::checks::brute_force::brute_force_cost;
use crate::checks::generate::rand_query;
use crate::data::rand_db;
use crate::exec::{run, sorted};
use crate::explain::explained;
use crate::join_graph::{Ctx, build_graph};
use crate::join_order::{Shape, dp, greedy, optimize};
use crate::logical::naive_logical;
use crate::physical::naive_physical;
use crate::rules::{PHASE1, PHASE2, rewrite};
use crate::util::Rng;

/// (a) DP == brute force over every join tree, for 40 random queries of 3 to 5 tables, with and without cross
/// products. Returns the number of comparisons.
pub fn dp_matches_brute_force() -> usize {
    let mut vr = Rng::new(7);
    let mut checked = 0;
    for case in 0..40 {
        let rdb = rand_db(&mut vr, 5, 400);
        let n = 3 + case % 3;
        let q = rand_query(&mut vr, &rdb, n);
        let rw = rewrite(&naive_logical(&q), &PHASE1, &rdb.cat, &mut BTreeMap::new());
        let g = build_graph(&rw, &rdb.cat);
        let ctx = Ctx::new(&rdb.cat, &g);
        for cross in [false, true] {
            let (d, b) = (
                dp(&ctx, Shape::Bushy, cross).map(|p| p.cost),
                brute_force_cost(&ctx, cross),
            );
            match (d, b) {
                (Some(d), Some(b)) => {
                    assert!((d - b).abs() <= 1e-9 * b.max(1.0), "DP {d} != brute {b}")
                }
                (None, None) => {}
                other => panic!("DP/brute disagree on feasibility: {other:?}"),
            }
            checked += 1;
        }
        let ld = dp(&ctx, Shape::LeftDeep, true).unwrap().cost;
        assert!(ld >= dp(&ctx, Shape::Bushy, true).unwrap().cost - 1e-9);
    }
    checked
}

/// What [`optimised_matches_naive`] saw.
pub struct Differential {
    /// Queries with at least one result row.
    pub nonempty: usize,
    /// The largest estimated cost after the first rule batch, divided by the cost before it.
    pub max_ratio: f64,
}

/// (b) and (c): 200 random queries on random small databases. The naive plan, both rewritten plans and the optimised
/// plan must return the same multiset of rows, and the first rule batch must never raise the estimated cost.
pub fn optimised_matches_naive() -> Differential {
    let mut dr = Rng::new(2024);
    let (mut nonempty, mut max_ratio) = (0, 0.0f64);
    for _ in 0..200 {
        let rdb = rand_db(&mut dr, 4, 12);
        let n = 2 + dr.below(3) as usize;
        let q = rand_query(&mut dr, &rdb, n);
        let nl = naive_logical(&q);
        let (p1, mut f) = (
            rewrite(&nl, &PHASE1, &rdb.cat, &mut BTreeMap::new()),
            BTreeMap::new(),
        );
        let p2 = rewrite(&p1, &PHASE2, &rdb.cat, &mut f);
        let (c0, c1) = (
            naive_physical(&nl, &rdb.cat).cost,
            naive_physical(&p1, &rdb.cat).cost,
        );
        assert!(c1 <= c0 * (1.0 + 1e-9), "rewrite raised cost {c0} -> {c1}");
        max_ratio = max_ratio.max(c1 / c0);
        let expect = sorted(run(&naive_physical(&nl, &rdb.cat), &rdb));
        assert_eq!(
            expect,
            sorted(run(&naive_physical(&p1, &rdb.cat), &rdb)),
            "phase-1 rewrite changed results"
        );
        assert_eq!(
            expect,
            sorted(run(&naive_physical(&p2, &rdb.cat), &rdb)),
            "pruning changed results"
        );
        let opt = optimize(&q, &rdb.cat).expect("a valid query");
        assert_eq!(
            expect,
            sorted(run(&opt, &rdb)),
            "optimised plan differs:\n{}",
            explained(&opt, &rdb.cat)
        );
        nonempty += !expect.is_empty() as usize;
    }
    Differential {
        nonempty,
        max_ratio,
    }
}

/// What [`greedy_never_beats_dp`] saw.
pub struct GreedyVsDp {
    /// Queries where greedy's plan was strictly more expensive.
    pub worse: usize,
    pub total: usize,
    /// The mean of greedy's cost divided by the DP's.
    pub mean_ratio: f64,
}

/// (d) greedy GOO against the bushy DP on 20 random 10-table queries: greedy is never cheaper.
pub fn greedy_never_beats_dp() -> GreedyVsDp {
    let mut gr = Rng::new(99);
    let (mut worse, mut sum_ratio, total) = (0, 0.0, 20);
    for _ in 0..total {
        let rdb = rand_db(&mut gr, 10, 3000);
        let q = rand_query(&mut gr, &rdb, 10);
        let rw = rewrite(&naive_logical(&q), &PHASE1, &rdb.cat, &mut BTreeMap::new());
        let g = build_graph(&rw, &rdb.cat);
        let ctx = Ctx::new(&rdb.cat, &g);
        let d = dp(&ctx, Shape::Bushy, false)
            .or_else(|| dp(&ctx, Shape::Bushy, true))
            .unwrap()
            .cost;
        let go = greedy(&ctx).cost;
        assert!(go >= d - 1e-9 * d, "greedy {go} beat DP {d}");
        worse += (go > d * 1.0001) as usize;
        sum_ratio += go / d;
    }
    GreedyVsDp {
        worse,
        total,
        mean_ratio: sum_ratio / total as f64,
    }
}
