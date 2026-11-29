//! The checks. `cargo test` runs each one as a test (`tests/checks.rs`), and the binary runs them all, in the order
//! of the old single file, printing their tables as they go. Each panics with a message when an estimator does not
//! behave as the literature says it should.

mod workload; // the random queries, and which of them have correlated predicates

use std::collections::HashMap;

use crate::Rng;
use crate::classic::{est_histjoin, est_independence};
use crate::learned::{Model, features, ridge};
use crate::planner::{EstFn, all_cards, order_cost, orders};
use crate::query::{Query, true_card};
use crate::schema::{Db, NT, TNAMES, gen_db};
use crate::sketch::est_sketch;
use crate::stats::{Stats, build_stats};
use crate::wander::est_wander;
use workload::{correlated, random_query};

/// The seeded database and the statistics built from it.
pub struct Lab {
    db: Db,
    stats: Stats,
}

/// q-error: how many times the estimate is off, in either direction (both sides clamped to at least 1).
fn qerr(est: f64, actual: f64) -> f64 {
    let (e, a) = (est.max(1.0), actual.max(1.0));
    (e / a).max(a / e)
}

/// The `p`-quantile of `v` (nearest rank).
fn pct(v: &[f64], p: f64) -> f64 {
    let mut s = v.to_vec();
    s.sort_by(|a, b| a.partial_cmp(b).unwrap());
    s[((s.len() - 1) as f64 * p).round() as usize]
}

fn wander_unbiased(db: &Db, s: &Stats, r: &mut Rng) {
    println!("\n== wander join unbiasedness: 12 queries x 200000 walks ==");
    let (mut ratios, mut n) = (vec![], 0);
    while ratios.len() < 12 {
        n += 1;
        let q = random_query(db, r, 3);
        let truth = true_card(db, &q);
        if truth < 200.0 {
            continue;
        }
        let est = est_wander(db, s, &q, 200_000, r);
        ratios.push(est / truth);
    }
    let mean = ratios.iter().sum::<f64>() / ratios.len() as f64;
    println!(
        "  est/true ratios: {}",
        ratios
            .iter()
            .map(|x| format!("{x:.3}"))
            .collect::<Vec<_>>()
            .join(" ")
    );
    println!("  mean ratio {mean:.3} (candidates drawn: {n})");
    assert!(
        (mean - 1.0).abs() < 0.1,
        "wander join must be unbiased, mean ratio {mean}"
    );
}

/// Builds the database and its statistics, and prints the schema.
pub fn build_lab() -> Lab {
    let db = gen_db(761);
    let stats = build_stats(&db);
    println!("== synthetic IMDB-like schema ==");
    for t in 0..NT {
        println!(
            "  {:<14} {:>6} rows, {} columns",
            TNAMES[t],
            db.rows(t),
            db.t[t].len()
        );
    }
    Lab { db, stats }
}

/// 12 queries with 200 000 walks each: the mean est/true ratio of wander join must be 1.
pub fn check_wander_unbiased(lab: &Lab) {
    wander_unbiased(&lab.db, &lab.stats, &mut Rng(100));
}

/// q-error of the five estimators over 500 unseen queries. Returns the learned model, trained on 1200 others.
pub fn check_qerror(lab: &Lab) -> Model {
    let (db, stats) = (&lab.db, &lab.stats);

    // Train the learned model on 1200 queries; test everything on 500 fresh ones.
    let mut tr = Rng(1);
    let train: Vec<Query> = (0..1200)
        .map(|i| random_query(db, &mut tr, 1 + i % 4))
        .collect();
    let xs: Vec<Vec<f64>> = train.iter().map(|q| features(db, stats, q)).collect();
    let ys: Vec<f64> = train
        .iter()
        .map(|q| (true_card(db, q) + 1.0).ln())
        .collect();
    let model = Model::new(ridge(&xs, &ys, 1.0));
    let mut te = Rng(2);
    let test: Vec<Query> = (0..500)
        .map(|i| random_query(db, &mut te, 1 + i % 4))
        .collect();
    let truth: Vec<f64> = test.iter().map(|q| true_card(db, q)).collect();

    let mut rs = Rng(3);
    type Method<'a> = (&'a str, Vec<f64>);
    let methods: Vec<Method> = vec![
        (
            "independence",
            test.iter().map(|q| est_independence(stats, q)).collect(),
        ),
        (
            "histogram-join",
            test.iter().map(|q| est_histjoin(db, stats, q)).collect(),
        ),
        (
            "wander (1000)",
            test.iter()
                .map(|q| est_wander(db, stats, q, 1000, &mut rs))
                .collect(),
        ),
        (
            "fast-agms",
            test.iter().map(|q| est_sketch(db, stats, q)).collect(),
        ),
        (
            "learned ridge",
            test.iter().map(|q| model.est(db, stats, q)).collect(),
        ),
    ];
    let qe = |m: &Vec<f64>, pick: &dyn Fn(usize) -> bool| -> Vec<f64> {
        (0..test.len())
            .filter(|&i| pick(i))
            .map(|i| qerr(m[i], truth[i]))
            .collect()
    };
    println!(
        "\n== q-error over 500 unseen queries with 1-4 tables ({} correlated-predicate queries) ==",
        test.iter().filter(|q| correlated(q)).count()
    );
    println!(
        "{:<16} {:>8} {:>8} {:>8} {:>10} | {:>12}",
        "method", "median", "p90", "p99", "max", "median(corr)"
    );
    let mut med_corr: HashMap<&str, f64> = HashMap::new();
    for (name, m) in &methods {
        let all = qe(m, &|_| true);
        let c = qe(m, &|i| correlated(&test[i]));
        let mc = pct(&c, 0.5);
        med_corr.insert(name, mc);
        println!(
            "{:<16} {:>8.2} {:>8.1} {:>8.1} {:>10.1} | {:>12.2}",
            name,
            pct(&all, 0.5),
            pct(&all, 0.9),
            pct(&all, 0.99),
            pct(&all, 1.0),
            mc
        );
    }
    println!("\nindependence q-error by number of tables (errors compound with joins):");
    let indep = &methods[0].1;
    let mut by_n = vec![];
    for n in 1..=4u32 {
        let v = qe(indep, &|i| test[i].mask.count_ones() == n);
        let (m, p90) = (pct(&v, 0.5), pct(&v, 0.9));
        println!(
            "  {n} table(s): n={:>3} median {:>7.2} p90 {:>9.1}",
            v.len(),
            m,
            p90
        );
        by_n.push(m);
    }
    assert!(
        med_corr["independence"] > med_corr["wander (1000)"],
        "independence must lose to sampling on correlated queries"
    );
    assert!(
        med_corr["independence"] > med_corr["learned ridge"],
        "independence must lose to the learned model on correlated queries"
    );
    assert!(
        by_n[3] > by_n[0],
        "independence error must compound with the number of joins"
    );
    model
}

/// The regret of the join order each estimator picks, over 100 queries of 3 to 5 tables.
pub fn check_plan_regret(lab: &Lab, model: &Model) {
    let (db, stats) = (&lab.db, &lab.stats);

    println!("\n== plan regret: 100 queries over 3-5 tables, C_out = sum of intermediate sizes ==");
    let mut rp = Rng(4);
    let plan_qs: Vec<Query> = (0..100)
        .map(|i| random_query(db, &mut rp, 3 + i % 3))
        .collect();
    let mut rw = Rng(5);
    let mut regrets: Vec<(&str, Vec<f64>)> = [
        "truth",
        "independence",
        "histogram-join",
        "wander (300)",
        "learned ridge",
    ]
    .iter()
    .map(|&n| (n, vec![]))
    .collect();
    for q in &plan_qs {
        let mut estimators: Vec<EstFn> = vec![
            Box::new(|s: &Query| true_card(db, s)),
            Box::new(|s: &Query| est_independence(stats, s)),
            Box::new(|s: &Query| est_histjoin(db, stats, s)),
            Box::new(|s: &Query| est_wander(db, stats, s, 300, &mut rw)),
            Box::new(|s: &Query| model.est(db, stats, s)),
        ];
        let cards: Vec<HashMap<u32, f64>> =
            estimators.iter_mut().map(|e| all_cards(e, q)).collect();
        let ords = orders(q.mask);
        let true_cost = |o: &Vec<usize>| order_cost(o, &cards[0]);
        let best = ords.iter().map(&true_cost).fold(f64::INFINITY, f64::min);
        for (i, (_, v)) in regrets.iter_mut().enumerate() {
            let pick = ords
                .iter()
                .min_by(|a, b| {
                    order_cost(a, &cards[i])
                        .partial_cmp(&order_cost(b, &cards[i]))
                        .unwrap()
                })
                .unwrap();
            v.push((true_cost(pick) + 1.0) / (best + 1.0)); // +1: a plan costing 0 rows is still 'optimal'
        }
    }
    println!(
        "{:<16} {:>10} {:>10} {:>10} {:>12}",
        "estimator", "mean", "p90", "max", "plans optimal"
    );
    for (name, v) in &regrets {
        let opt = v.iter().filter(|&&x| x < 1.0 + 1e-9).count();
        println!(
            "{:<16} {:>10.3} {:>10.3} {:>10.2} {:>10}/100",
            name,
            v.iter().sum::<f64>() / v.len() as f64,
            pct(v, 0.9),
            pct(v, 1.0),
            opt
        );
        assert!(
            v.iter().all(|&x| x >= 1.0 - 1e-9),
            "{name}: regret below 1 is impossible"
        );
    }
    assert!(
        regrets[0].1.iter().all(|&x| (x - 1.0).abs() < 1e-9),
        "the planner fed true cardinalities must be optimal"
    );
}
