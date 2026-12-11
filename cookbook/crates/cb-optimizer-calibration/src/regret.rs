//! Plan regret: how much slower is the plan the model chose than the best plan, measured by running both?
use crate::engine::{Counters, Db, Plan, Query, all_plans, execute, truth};
use crate::model::{Cards, Est, Stats, Weights, choose, estimate, exact_est};

/// Every plan's measured counters for one query.
pub struct Runs {
    pub query: Query,
    pub plans: Vec<(Plan, Counters)>,
}

pub fn run_all(db: &Db, q: &Query) -> Runs {
    let plans = all_plans();
    let mut out = Vec::new();
    let mut reference = None;
    for p in plans {
        let (rows, c) = execute(db, &p, q);
        match &reference {
            None => reference = Some(rows),
            Some(r) => assert_eq!(*r, rows, "plans disagree on the answer for {q:?}"),
        }
        out.push((p, c));
    }
    Runs { query: *q, plans: out }
}

#[derive(Clone, Copy, Debug)]
pub enum CardsSource {
    Estimated(Cards),
    /// the true cardinalities
    Exact,
}

#[derive(Clone, Debug, Default)]
pub struct Regret {
    pub mean: f64,
    pub p95: f64,
    pub max: f64,
    /// fraction of queries whose chosen plan is more than 1.5x the best
    pub bad: f64,
    /// fraction that chose the best plan
    pub optimal: f64,
}

/// Choose a plan for every query with `planner_weights` and `cards`, and charge it at `hardware` prices (what it really costs, from the measured
/// counters). The best plan is the cheapest at hardware prices.
pub fn regret(db: &Db, st: &Stats, runs: &[Runs], planner_weights: &Weights, cards: CardsSource, hardware: &Weights) -> Regret {
    let mut ratios = Vec::new();
    let mut optimal = 0;
    for r in runs {
        let est: Est = match cards {
            CardsSource::Estimated(c) => estimate(st, &r.query, c),
            CardsSource::Exact => exact_est(&truth(db, &r.query)),
        };
        let chosen = choose(st, planner_weights, &est);
        let time = |p: &Plan| hardware.cost(&r.plans.iter().find(|(q, _)| q == p).unwrap().1);
        let best = r.plans.iter().map(|(_, c)| hardware.cost(c)).fold(f64::INFINITY, f64::min);
        let ratio = time(&chosen) / best;
        optimal += (ratio <= 1.0 + 1e-9) as usize;
        ratios.push(ratio);
    }
    ratios.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let n = ratios.len() as f64;
    Regret {
        mean: ratios.iter().sum::<f64>() / n,
        p95: ratios[((ratios.len() as f64 * 0.95) as usize).min(ratios.len() - 1)],
        max: *ratios.last().unwrap(),
        bad: ratios.iter().filter(|&&x| x > 1.5).count() as f64 / n,
        optimal: optimal as f64 / n,
    }
}

/// A random workload where the y range hugs the x range (columns that move together, like price and tax), with some independent ranges mixed in.
pub fn workload(n: usize, correlated_share: f64, seed: u64) -> Vec<Query> {
    let mut rng = crate::Rng(seed ^ 0xBEEF);
    (0..n)
        .map(|_| {
            // widths from a few values to most of the domain, log-uniformly, so the workload crosses every plan's break-even point
            let width = (2.0 + (crate::engine::DOMAIN as f64 / 2.0).powf(rng.unit())) as u32;
            let x_lo = rng.below((crate::engine::DOMAIN - width) as usize) as u32;
            let x_hi = x_lo + width;
            if rng.unit() < correlated_share {
                let y_hi = (x_hi + 20).min(crate::engine::DOMAIN);
                Query { x_lo, x_hi, y_lo: x_lo, y_hi }
            } else {
                let yw = (2.0 + (crate::engine::DOMAIN as f64 / 2.0).powf(rng.unit())) as u32;
                let y_lo = rng.below((crate::engine::DOMAIN - yw) as usize) as u32;
                Query { x_lo, x_hi, y_lo, y_hi: y_lo + yw }
            }
        })
        .collect()
}
