use optimizer_calibration::Rng;
use optimizer_calibration::engine::{Counters, DOMAIN, Db, FEATURES, Join, Plan, Query, all_plans, execute, truth};
use optimizer_calibration::fit::{Observation, fit_alpha, fit_weights, mape, observe, q_error, spearman};
use optimizer_calibration::model::{Cards, Stats, Weights, default_weights, estimate, exact_est, hardware_weights, predict};
use optimizer_calibration::regret::{CardsSource, Runs, regret, run_all, workload};
use std::sync::OnceLock;

struct Fixture {
    db: Db,
    st: Stats,
    train: Vec<Runs>,
    test: Vec<Runs>,
}

fn fx() -> &'static Fixture {
    static F: OnceLock<Fixture> = OnceLock::new();
    F.get_or_init(|| {
        let db = Db::generate(6000, 1500, 2000, 1.0, 1);
        let st = Stats::analyze(&db, 100);
        let train = workload(60, 1.0, 11).iter().map(|q| run_all(&db, q)).collect();
        let test = workload(60, 1.0, 12).iter().map(|q| run_all(&db, q)).collect();
        Fixture { db, st, train, test }
    })
}

fn rows_of(runs: &[Runs], w: &Weights, noise: f64, seed: u64) -> Vec<([f64; FEATURES], f64)> {
    let mut r = Rng(seed);
    runs.iter().flat_map(|x| x.plans.iter()).map(|(_, c)| (c.to_vec(), w.cost(c) * (1.0 + (r.unit() - 0.5) * 2.0 * noise))).collect()
}

// ---- the engine -------------------------------------------------------------------------------------------------------------------------

#[test]
fn every_plan_returns_the_same_rows() {
    // run_all asserts agreement on each query; the fixture ran 120 of them. Check the edges too.
    let db = &fx().db;
    for q in [
        Query { x_lo: 0, x_hi: DOMAIN, y_lo: 0, y_hi: DOMAIN },
        Query { x_lo: 500, x_hi: 500, y_lo: 0, y_hi: DOMAIN },
        Query { x_lo: 0, x_hi: 1, y_lo: 0, y_hi: 1 },
        Query { x_lo: 10, x_hi: 20, y_lo: 900, y_hi: 910 },
    ] {
        let r = run_all(db, &q);
        assert_eq!(r.plans.len(), 10);
    }
    let (rows, _) = execute(db, &all_plans()[0], &Query { x_lo: 0, x_hi: DOMAIN, y_lo: 0, y_hi: DOMAIN });
    let t = truth(db, &Query { x_lo: 0, x_hi: DOMAIN, y_lo: 0, y_hi: DOMAIN });
    assert_eq!(rows.len(), t.matches);
}

#[test]
fn generation_is_deterministic() {
    let a = Db::generate(500, 100, 150, 0.5, 9);
    let b = Db::generate(500, 100, 150, 0.5, 9);
    assert_eq!(a.s, b.s);
    assert_eq!(a.r_x_idx, b.r_x_idx);
    assert_ne!(a.s, Db::generate(500, 100, 150, 0.5, 10).s);
}

#[test]
fn counters_equal_predictions_when_cardinalities_are_exact() {
    let f = fx();
    for r in &f.test {
        let e = exact_est(&truth(&f.db, &r.query));
        for (p, c) in &r.plans {
            let pr = predict(&f.st, p, &e);
            let (a, b) = (c.to_vec(), pr.to_vec());
            for j in 0..FEATURES {
                if j == 6 && p.join == Join::SortMerge {
                    continue; // comparator calls against n log n: checked separately
                }
                assert_eq!(a[j], b[j], "{p:?} feature {j} for {:?}", r.query);
            }
        }
    }
}

#[test]
fn sort_comparisons_are_close_to_n_log_n() {
    let f = fx();
    let mut worst: f64 = 1.0;
    for r in &f.test {
        let e = exact_est(&truth(&f.db, &r.query));
        for (p, c) in r.plans.iter().filter(|(p, _)| p.join == Join::SortMerge) {
            let pr = predict(&f.st, p, &e);
            worst = worst.max(q_error(pr.compares as f64, c.compares as f64));
        }
    }
    assert!(worst < 1.3, "predicted sort comparisons are off by {worst:.2}x");
}

// ---- fitting ------------------------------------------------------------------------------------------------------------------------

#[test]
fn exact_measurements_recover_the_weights() {
    let f = fx();
    let hw = hardware_weights();
    let w = fit_weights(&rows_of(&f.train, &hw, 0.0, 1));
    for (j, fitted) in w.iter().enumerate() {
        let err = (fitted - hw.0[j]).abs() / hw.0[j];
        assert!(err < 0.02, "weight {j}: fitted {fitted} vs true {}", hw.0[j]);
    }
}

#[test]
fn noisy_measurements_give_usable_weights() {
    let f = fx();
    let hw = hardware_weights();
    let w = Weights(fit_weights(&rows_of(&f.train, &hw, 0.05, 2)));
    let measured: Vec<f64> = f.test.iter().flat_map(|r| r.plans.iter().map(|(_, c)| hw.cost(c))).collect();
    let pred: Vec<f64> = f.test.iter().flat_map(|r| r.plans.iter().map(|(_, c)| w.cost(c))).collect();
    assert!(mape(&pred, &measured) < 0.05, "{}", mape(&pred, &measured));
}

#[test]
fn weights_are_never_negative() {
    // time = 10 a - 3 b: an unconstrained fit would give b a negative price; a cost cannot go below zero
    let mut rows = Vec::new();
    let mut r = Rng(3);
    for _ in 0..50 {
        let (a, b) = (50.0 + r.below(100) as f64, 1.0 + r.below(100) as f64);
        let mut x = [0.0; FEATURES];
        x[0] = a;
        x[1] = b;
        rows.push((x, 10.0 * a - 3.0 * b));
    }
    let w = fit_weights(&rows);
    assert!(w.iter().all(|&x| x >= 0.0), "{w:?}");
    assert_eq!(w[1], 0.0);
}

#[test]
fn fitting_is_relative_not_absolute() {
    // one huge measurement must not drown out many small ones
    let mut rows = Vec::new();
    for i in 1..=40 {
        let mut x = [0.0; FEATURES];
        x[0] = i as f64;
        rows.push((x, 2.0 * i as f64));
    }
    let mut big = [0.0; FEATURES];
    big[0] = 1e9;
    rows.push((big, 4.0e9)); // an outlier at a different price per unit
    let w = fit_weights(&rows);
    assert!((w[0] - 2.0).abs() < 0.2, "{}", w[0]);
}

#[test]
fn calibrating_on_one_kind_of_plan_leaves_other_plans_unpriced() {
    let f = fx();
    let hw = hardware_weights();
    let only_hash: Vec<([f64; FEATURES], f64)> =
        f.train.iter().flat_map(|r| r.plans.iter().filter(|(p, _)| matches!(p.join, Join::HashBuildR | Join::HashBuildS))).map(|(_, c)| (c.to_vec(), hw.cost(c))).collect();
    let w = Weights(fit_weights(&only_hash));
    assert_eq!(w.0[6], 0.0, "no run did a comparison, so its price stays at zero");
    assert_eq!(w.0[7], 0.0, "no run probed an index");
    let (mut hash_err, mut other_err) = (vec![], vec![]);
    for r in &f.test {
        for (p, c) in &r.plans {
            let e = ((w.cost(c) - hw.cost(c)) / hw.cost(c)).abs();
            if matches!(p.join, Join::HashBuildR | Join::HashBuildS) { hash_err.push(e) } else { other_err.push(e) }
        }
    }
    let mean = |v: &[f64]| v.iter().sum::<f64>() / v.len() as f64;
    assert!(mean(&hash_err) < 0.02);
    assert!(mean(&other_err) > 0.3, "{}", mean(&other_err));
}

#[test]
fn collinear_counters_fit_the_data_but_not_the_prices() {
    // In index-scan plans with a hash join on this data, every counter is proportional to the number of x-matching rows (y follows x, so the rows
    // that pass both predicates are almost all of them). The data cannot say which counter owns the cost: the fit is excellent and the split is wrong.
    let f = fx();
    let hw = hardware_weights();
    let rows: Vec<([f64; FEATURES], f64)> = f
        .train
        .iter()
        .flat_map(|r| r.plans.iter().filter(|(p, _)| p.access == optimizer_calibration::engine::Access::IndexScan && matches!(p.join, Join::HashBuildR | Join::HashBuildS)))
        .map(|(_, c)| (c.to_vec(), hw.cost(c)))
        .collect();
    let w = fit_weights(&rows);
    let pred: Vec<f64> = rows.iter().map(|r| r.0.iter().zip(w.iter()).map(|(f, w)| f * w).sum()).collect();
    let actual: Vec<f64> = rows.iter().map(|r| r.1).collect();
    assert!(mape(&pred, &actual) < 0.03, "in-sample error {}", mape(&pred, &actual));
    let off = (0..FEATURES).filter(|&j| hw.0[j] > 0.0 && (w[j] - hw.0[j]).abs() / hw.0[j] > 0.5).count();
    assert!(off >= 2, "several individual prices should be far from the truth ({off})");
}

#[test]
fn spearman_and_q_error_behave() {
    assert!((spearman(&[1.0, 2.0, 3.0, 4.0], &[10.0, 20.0, 30.0, 40.0]) - 1.0).abs() < 1e-12);
    assert!((spearman(&[1.0, 2.0, 3.0, 4.0], &[4.0, 3.0, 2.0, 1.0]) + 1.0).abs() < 1e-12);
    assert!(spearman(&[1.0, 1.0, 1.0], &[1.0, 2.0, 3.0]).abs() < 1e-12, "ties on one side carry no information");
    assert_eq!(q_error(10.0, 100.0), 10.0);
    assert_eq!(q_error(100.0, 10.0), 10.0);
    assert_eq!(q_error(0.0, 0.0), 1.0);
    assert_eq!(q_error(0.2, 3.0), 3.0, "an estimate below one row is read as one row");
    // ties on both sides get the average of the ranks they span
    let rho = spearman(&[1.0, 1.0, 2.0, 3.0], &[1.0, 2.0, 3.0, 3.0]);
    assert!((rho - 8.0 / 9.0).abs() < 1e-9, "{rho}");
}

#[test]
fn calibrated_weights_rank_plans_better_than_defaults() {
    let f = fx();
    let hw = hardware_weights();
    let w = Weights(fit_weights(&rows_of(&f.train, &hw, 0.05, 4)));
    let mean_rho = |w: &Weights| {
        f.test
            .iter()
            .map(|r| spearman(&r.plans.iter().map(|(_, c)| w.cost(c)).collect::<Vec<_>>(), &r.plans.iter().map(|(_, c)| hw.cost(c)).collect::<Vec<_>>()))
            .sum::<f64>()
            / f.test.len() as f64
    };
    assert!(mean_rho(&w) > 0.98, "{}", mean_rho(&w));
    assert!(mean_rho(&default_weights()) < 0.9, "{}", mean_rho(&default_weights()));
}

// ---- cardinalities ------------------------------------------------------------------------------------------------------------------

#[test]
fn single_column_histograms_are_accurate() {
    let f = fx();
    let mut worst: f64 = 1.0;
    for r in &f.test {
        let q = &r.query;
        let t = truth(&f.db, q);
        if t.x_rows >= 200 {
            worst = worst.max(q_error(f.st.sel_x(q) * f.st.nr as f64, t.x_rows as f64));
        }
    }
    assert!(worst < 1.2, "{worst}");
}

#[test]
fn independence_is_far_off_on_correlated_columns_and_fine_on_independent_ones() {
    let f = fx();
    let med = |mut v: Vec<f64>| {
        v.sort_by(|a, b| a.partial_cmp(b).unwrap());
        v[v.len() / 2]
    };
    let corr = med(f.test.iter().map(|r| q_error(estimate(&f.st, &r.query, Cards::Independence).rows, truth(&f.db, &r.query).rows as f64)).collect());
    assert!(corr > 5.0, "{corr}");
    let idb = Db::generate(6000, 1500, 2000, 0.0, 3);
    let ist = Stats::analyze(&idb, 100);
    let ind = med(workload(60, 0.0, 21).iter().map(|q| q_error(estimate(&ist, q, Cards::Independence).rows, truth(&idb, q).rows as f64)).collect());
    assert!(ind < 1.5, "{ind}");
}

#[test]
fn alpha_is_learned_from_executed_queries() {
    let f = fx();
    let obs: Vec<Observation> = f.train.iter().map(|r| observe(&f.st, &r.query, truth(&f.db, &r.query).rows)).collect();
    assert!(fit_alpha(&obs) < 0.1, "perfectly aligned predicates: alpha {}", fit_alpha(&obs));
    // synthetic: independent selectivities give 1
    let ind: Vec<Observation> = (1..20).map(|i| Observation { sel_x: i as f64 / 20.0, sel_y: (21 - i) as f64 / 25.0, actual: (i as f64 / 20.0) * ((21 - i) as f64 / 25.0) }).collect();
    assert!((fit_alpha(&ind) - 1.0).abs() < 0.02);
    // the learned exponent generalises to queries it has not seen
    let a = fit_alpha(&obs);
    for r in &f.test {
        let actual = truth(&f.db, &r.query).rows as f64;
        if actual >= 100.0 {
            let e = estimate(&f.st, &r.query, Cards::Alpha(a)).rows;
            assert!(q_error(e, actual) < 1.3, "{:?}", r.query);
        }
    }
}

#[test]
fn one_exponent_cannot_describe_a_mixed_workload() {
    let f = fx();
    let mixed = workload(80, 0.5, 31);
    let obs: Vec<Observation> = mixed.iter().map(|q| observe(&f.st, q, truth(&f.db, q).rows)).collect();
    let a = fit_alpha(&obs);
    assert!(a > 0.2 && a < 0.95, "a compromise between the two kinds of query: {a}");
    let worst = mixed.iter().map(|q| q_error(estimate(&f.st, q, Cards::Alpha(a)).rows, truth(&f.db, q).rows as f64)).fold(0.0, f64::max);
    assert!(worst > 3.0, "{worst}");
}

// ---- regret -------------------------------------------------------------------------------------------------------------------------

#[test]
fn regret_with_true_prices_and_exact_cardinalities_is_one() {
    let f = fx();
    let r = regret(&f.db, &f.st, &f.test, &hardware_weights(), CardsSource::Exact, &hardware_weights());
    assert!(r.mean < 1.01, "{r:?}");
    assert!(r.max < 1.05, "{r:?}");
}

#[test]
fn wrong_constants_cost_more_than_fitted_ones() {
    let f = fx();
    let hw = hardware_weights();
    let fitted = Weights(fit_weights(&rows_of(&f.train, &hw, 0.05, 5)));
    for src in [CardsSource::Exact, CardsSource::Estimated(Cards::Independence)] {
        let d = regret(&f.db, &f.st, &f.test, &default_weights(), src, &hw);
        let c = regret(&f.db, &f.st, &f.test, &fitted, src, &hw);
        assert!(d.mean > c.mean + 0.1, "default {d:?} vs fitted {c:?}");
        assert!(d.max > c.max);
    }
}

#[test]
fn wrong_cardinalities_cost_something_even_with_right_constants() {
    let f = fx();
    let hw = hardware_weights();
    let ind = regret(&f.db, &f.st, &f.test, &hw, CardsSource::Estimated(Cards::Independence), &hw);
    let exact = regret(&f.db, &f.st, &f.test, &hw, CardsSource::Exact, &hw);
    assert!(ind.optimal < exact.optimal - 0.05, "{ind:?} vs {exact:?}");
    assert!(ind.max > exact.max);
}

#[test]
fn learning_the_correlation_repairs_the_plans() {
    let f = fx();
    let hw = hardware_weights();
    let obs: Vec<Observation> = f.train.iter().map(|r| observe(&f.st, &r.query, truth(&f.db, &r.query).rows)).collect();
    let a = fit_alpha(&obs);
    let learned = regret(&f.db, &f.st, &f.test, &hw, CardsSource::Estimated(Cards::Alpha(a)), &hw);
    let ind = regret(&f.db, &f.st, &f.test, &hw, CardsSource::Estimated(Cards::Independence), &hw);
    assert!(learned.mean < ind.mean);
    assert!(learned.optimal > 0.95);
}

#[test]
fn better_cardinalities_can_make_plans_worse_when_constants_are_wrong() {
    // with the default weights, exact cardinalities pick a worse plan on average than the independence estimate does: the
    // underestimate of rows happens to push the planner away from what the wrong constants over-rate. Two errors partly cancelled.
    let f = fx();
    let hw = hardware_weights();
    let ind = regret(&f.db, &f.st, &f.test, &default_weights(), CardsSource::Estimated(Cards::Independence), &hw);
    let exact = regret(&f.db, &f.st, &f.test, &default_weights(), CardsSource::Exact, &hw);
    assert!(exact.mean > ind.mean, "exact {exact:?} vs independence {ind:?}");
}

#[test]
fn counters_default_is_zero() {
    assert_eq!(Counters::default().to_vec(), [0.0; FEATURES]);
    let p = Plan { access: optimizer_calibration::engine::Access::SeqScan, join: Join::NestedLoop };
    assert_eq!(all_plans().len(), 10);
    assert!(all_plans().contains(&p));
}

#[test]
fn a_sort_merge_counts_its_merge_steps() {
    // ten rows with keys 0..9 against ten S rows with the same keys: any comparison sort needs at least n - 1 comparisons for each side, and the
    // merge takes at least one step per matched row
    let db = Db {
        r: (0..10).map(|k| optimizer_calibration::engine::RRow { k, x: 5, y: 5 }).collect(),
        s: (0..10).map(|k| (k, k)).collect(),
        r_x_idx: (0..10).map(|i| (5, i)).collect(),
        s_k_idx: (0..10).map(|k| (k, k)).collect(),
        nk: 10,
    };
    let p = Plan { access: optimizer_calibration::engine::Access::SeqScan, join: Join::SortMerge };
    let (rows, c) = execute(&db, &p, &Query { x_lo: 0, x_hi: 10, y_lo: 0, y_hi: 10 });
    assert_eq!(rows.len(), 10);
    assert!(c.compares >= 9 + 9 + 10, "{}", c.compares);
}

#[test]
fn estimated_join_output_follows_the_match_fraction() {
    let f = fx();
    let a = fit_alpha(&f.train.iter().map(|r| observe(&f.st, &r.query, truth(&f.db, &r.query).rows)).collect::<Vec<_>>());
    for r in &f.test {
        let t = truth(&f.db, &r.query);
        if t.matches >= 100 {
            let e = estimate(&f.st, &r.query, Cards::Alpha(a));
            assert!(q_error(e.matches, t.matches as f64) < 1.4, "{:?}: {} vs {}", r.query, e.matches, t.matches);
        }
    }
}

#[test]
fn regret_equals_a_direct_computation() {
    let f = fx();
    let hw = hardware_weights();
    let w = default_weights();
    let mut ratios = Vec::new();
    for r in &f.test {
        let e = exact_est(&truth(&f.db, &r.query));
        let chosen = optimizer_calibration::model::choose(&f.st, &w, &e);
        let t = |p: &Plan| hw.cost(&r.plans.iter().find(|(q, _)| q == p).unwrap().1);
        let best = r.plans.iter().map(|(p, _)| t(p)).fold(f64::INFINITY, f64::min);
        ratios.push(t(&chosen) / best);
    }
    let want = ratios.iter().sum::<f64>() / ratios.len() as f64;
    let got = regret(&f.db, &f.st, &f.test, &w, CardsSource::Exact, &hw);
    assert!((got.mean - want).abs() < 1e-12, "{} vs {want}", got.mean);
    assert!(ratios.iter().all(|&x| x >= 1.0 - 1e-12));
    assert!((got.max - ratios.iter().cloned().fold(0.0, f64::max)).abs() < 1e-12);
}
