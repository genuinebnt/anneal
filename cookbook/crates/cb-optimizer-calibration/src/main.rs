use optimizer_calibration::engine::{Counters, Db, FEATURE_NAMES, Join, Plan, Query, all_plans, execute, run, truth};
use optimizer_calibration::fit::{fit_alpha, fit_weights, mape, observe, q_error, spearman};
use optimizer_calibration::model::{Cards, Stats, Weights, default_weights, estimate, hardware_weights, predict};
use optimizer_calibration::regret::{CardsSource, regret, run_all, workload};
use optimizer_calibration::Rng;
use std::time::Instant;

fn name(p: &Plan) -> String {
    format!("{:?}+{:?}", p.access, p.join)
}

fn main() {
    let db = Db::generate(6000, 1500, 2000, 1.0, 1);
    let st = Stats::analyze(&db, 100);
    let hw = hardware_weights();
    println!("R: {} rows, S: {} rows, join keys drawn from {} values (so {:.0}% of R's rows find a partner); y follows x within 20", db.r.len(), db.s.len(), db.nk, st.match_fraction() * 100.0);

    println!("\n== 1. One query, ten plans ==");
    let q = Query { x_lo: 300, x_hi: 340, y_lo: 300, y_hi: 360 };
    let t = truth(&db, &q);
    let est_ind = estimate(&st, &q, Cards::Independence);
    println!("x in [300,340) and y in [300,360): true rows {}, independence estimate {:.0} (q-error {:.1})", t.rows, est_ind.rows, q_error(est_ind.rows, t.rows as f64));
    println!("{:<26} {:>8} {:>8} {:>7} {:>8} {:>8} {:>10} {:>9}", "plan", "seq", "heap", "hash", "compares", "probes", "time (us)", "cost est us");
    for p in all_plans() {
        let (_, c) = execute(&db, &p, &q);
        let pred = predict(&st, &p, &estimate(&st, &q, Cards::Independence));
        println!("{:<26} {:>8} {:>8} {:>7} {:>8} {:>8} {:>10.0} {:>12.0}", name(&p), c.seq_tuples, c.heap_fetches, c.hash_build + c.hash_probe, c.compares, c.index_probes, hw.cost(&c) / 1000.0, default_weights().cost(&pred) / 1000.0);
    }
    println!("(time = measured counters at the machine's true prices; default est = the default weights applied to counters predicted from the independence estimate. The default weights pick SeqScan+IndexNL, which is twice as slow as the best plan)");

    println!("\n== 2. Fitting the weights ==");
    let train = workload(60, 1.0, 11);
    let test = workload(60, 1.0, 12);
    let train_runs: Vec<_> = train.iter().map(|q| run_all(&db, q)).collect();
    let test_runs: Vec<_> = test.iter().map(|q| run_all(&db, q)).collect();
    let mut rows = Vec::new();
    let mut noise = Rng(5);
    for r in &train_runs {
        for (_, c) in &r.plans {
            // a measurement is the true time with 5% multiplicative noise
            let t = hw.cost(c) * (1.0 + (noise.unit() - 0.5) * 0.1);
            rows.push((c.to_vec(), t));
        }
    }
    let fitted = Weights(fit_weights(&rows));
    println!("{} measurements (60 queries x 10 plans, 5% noise)", rows.len());
    println!("{:<14} {:>10} {:>10} {:>8}", "counter", "true ns", "fitted ns", "error");
    for (j, n) in FEATURE_NAMES.iter().enumerate() {
        println!("{:<14} {:>10.2} {:>10.2} {:>7.1}%", n, hw.0[j], fitted.0[j], 100.0 * (fitted.0[j] - hw.0[j]) / hw.0[j]);
    }
    let measured: Vec<f64> = test_runs.iter().flat_map(|r| r.plans.iter().map(|(_, c)| hw.cost(c))).collect();
    let by = |w: &Weights| -> Vec<f64> { test_runs.iter().flat_map(|r| r.plans.iter().map(|(_, c)| w.cost(c))).collect() };
    println!("on 60 held-out queries: relative error of cost vs time: fitted {:.1}%, default weights {:.0}%", 100.0 * mape(&by(&fitted), &measured), 100.0 * mape(&by(&default_weights()), &measured));
    let per_query = |w: &Weights| -> f64 { test_runs.iter().map(|r| spearman(&r.plans.iter().map(|(_, c)| w.cost(c)).collect::<Vec<_>>(), &r.plans.iter().map(|(_, c)| hw.cost(c)).collect::<Vec<_>>())).sum::<f64>() / test_runs.len() as f64 };
    println!("mean rank correlation between a query's plans by cost and by time: fitted {:.3}, default {:.3}", per_query(&fitted), per_query(&default_weights()));

    // the same weights on data where the predicates are independent: the counters no longer move together
    let db_i = Db::generate(6000, 1500, 2000, 0.0, 3);
    let st_i0 = Stats::analyze(&db_i, 100);
    let runs_i: Vec<_> = workload(40, 0.0, 41).iter().map(|q| run_all(&db_i, q)).collect();
    let meas_i: Vec<f64> = runs_i.iter().flat_map(|r| r.plans.iter().map(|(_, c)| hw.cost(c))).collect();
    let pred_i: Vec<f64> = runs_i.iter().flat_map(|r| r.plans.iter().map(|(_, c)| fitted.cost(c))).collect();
    let reg_i = regret(&db_i, &st_i0, &runs_i, &fitted, CardsSource::Exact, &hw);
    println!("the same fitted weights on a table whose columns are independent: cost error {:.1}%, regret {:.2}x mean / {:.1}x worst", 100.0 * mape(&pred_i, &meas_i), reg_i.mean, reg_i.max);

    println!("\n== 3. Calibrate on the wrong runs ==");
    let hash_only: Vec<([f64; 9], f64)> = train_runs.iter().flat_map(|r| r.plans.iter().filter(|(p, _)| matches!(p.join, Join::HashBuildR | Join::HashBuildS))).map(|(_, c): &(Plan, Counters)| (c.to_vec(), hw.cost(c))).collect();
    let narrow = Weights(fit_weights(&hash_only));
    println!("fitted on hash-join runs only ({} of {} measurements):", hash_only.len(), rows.len());
    println!("{:<14} {:>10} {:>10}", "counter", "true ns", "fitted ns");
    for (j, n) in FEATURE_NAMES.iter().enumerate() {
        println!("{:<14} {:>10.2} {:>10.2}", n, hw.0[j], narrow.0[j]);
    }
    let hash_idx: Vec<usize> = test_runs.iter().flat_map(|r| r.plans.iter()).enumerate().filter(|(_, (p, _))| matches!(p.join, Join::HashBuildR | Join::HashBuildS)).map(|(i, _)| i).collect();
    let other_idx: Vec<usize> = (0..measured.len()).filter(|i| !hash_idx.contains(i)).collect();
    let pred = by(&narrow);
    let sub = |idx: &[usize], v: &[f64]| -> Vec<f64> { idx.iter().map(|&i| v[i]).collect() };
    println!("error on hash-join plans {:.1}%, on the other plans {:.0}%", 100.0 * mape(&sub(&hash_idx, &pred), &sub(&hash_idx, &measured)), 100.0 * mape(&sub(&other_idx, &pred), &sub(&other_idx, &measured)));
    println!("(a counter the calibration runs never exercise keeps a weight of zero, and plans that use it look free)");

    println!("\n== 4. Cardinalities: independence against a learned exponent ==");
    let obs: Vec<_> = train.iter().zip(&train_runs).map(|(q, _)| observe(&st, q, truth(&db, q).rows)).collect();
    let alpha = fit_alpha(&obs);
    println!("alpha fitted from {} executed queries: {:.2} (1 = independent columns, 0 = the second predicate adds nothing)", obs.len(), alpha);
    let med = |mut v: Vec<f64>| {
        v.sort_by(|a, b| a.partial_cmp(b).unwrap());
        v[v.len() / 2]
    };
    for (label, cards) in [("independence", Cards::Independence), ("learned alpha", Cards::Alpha(alpha))] {
        let qe: Vec<f64> = test.iter().map(|q| q_error(estimate(&st, q, cards).rows, truth(&db, q).rows as f64)).collect();
        let worst = qe.iter().cloned().fold(0.0, f64::max);
        println!("{label:<14} q-error on held-out queries: median {:.1}, worst {:.0}", med(qe), worst);
    }
    let mixed = workload(60, 0.6, 13);
    let obs_m: Vec<_> = mixed.iter().map(|q| observe(&st, q, truth(&db, q).rows)).collect();
    let alpha_m = fit_alpha(&obs_m);
    let mixed_test = workload(60, 0.6, 14);
    for (label, cards) in [("independence", Cards::Independence), ("learned alpha", Cards::Alpha(alpha_m))] {
        let qe: Vec<f64> = mixed_test.iter().map(|q| q_error(estimate(&st, q, cards).rows, truth(&db, q).rows as f64)).collect();
        println!("mixed workload (60% aligned ranges, 40% unrelated): alpha {:.2}; {label:<14} q-error median {:.1}", if label == "independence" { 1.0 } else { alpha_m }, med(qe));
    }
    let indep_db = Db::generate(6000, 1500, 2000, 0.0, 3);
    let st_i = Stats::analyze(&indep_db, 100);
    let qs = workload(60, 0.0, 21);
    let obs_i: Vec<_> = qs.iter().map(|q| observe(&st_i, q, truth(&indep_db, q).rows)).collect();
    println!("on a table whose columns really are independent, the fitted alpha is {:.2}", fit_alpha(&obs_i));

    println!("\n== 5. Regret: which error costs more? ==");
    println!("each cell: mean / worst slowdown of the chosen plan against the best plan, and the share of queries that chose the best (60 held-out queries)");
    println!("{:<26} {:<24} {:<24} {:<24}", "constants", "independence", "learned alpha", "exact cardinalities");
    for (label, w) in [("default weights", default_weights()), ("fitted weights", fitted.clone()), ("true prices", hw.clone())] {
        let mut cells = Vec::new();
        for src in [CardsSource::Estimated(Cards::Independence), CardsSource::Estimated(Cards::Alpha(alpha)), CardsSource::Exact] {
            let r = regret(&db, &st, &test_runs, &w, src, &hw);
            cells.push(format!("{:.2}x / {:.1}x / {:.0}%", r.mean, r.max, r.optimal * 100.0));
        }
        println!("{label:<26} {:<24} {:<24} {:<24}", cells[0], cells[1], cells[2]);
    }

    println!("\n== 6. The same calibration on this machine's clock ==");
    let reps = 3;
    let time_runs = |rs: &[optimizer_calibration::regret::Runs]| -> Vec<Vec<f64>> {
        rs.iter()
            .map(|r| {
                r.plans
                    .iter()
                    .map(|(p, _)| {
                        let mut times: Vec<f64> = (0..reps)
                            .map(|_| {
                                let t0 = Instant::now();
                                let _ = run(&db, p, &r.query);
                                t0.elapsed().as_secs_f64() * 1e9
                            })
                            .collect();
                        times.sort_by(|a, b| a.partial_cmp(b).unwrap());
                        times[reps / 2]
                    })
                    .collect()
            })
            .collect()
    };
    let real_train = time_runs(&train_runs[..40]);
    let real_test = time_runs(&test_runs[..40]);
    let mut real_rows = Vec::new();
    for (r, ts) in train_runs.iter().zip(&real_train) {
        for ((_, c), t) in r.plans.iter().zip(ts) {
            real_rows.push((c.to_vec(), *t));
        }
    }
    let real = Weights(fit_weights(&real_rows));
    let seq = real.0[0].max(1e-9);
    println!("fitted from {} wall-clock measurements (median of {reps}); weights in ns and relative to a sequential tuple:", real_rows.len());
    println!("{:<14} {:>12} {:>10} {:>14}", "counter", "fitted ns", "x seq", "default x seq");
    for (j, n) in FEATURE_NAMES.iter().enumerate() {
        println!("{:<14} {:>12.2} {:>10.1} {:>14.1}", n, real.0[j], real.0[j] / seq, default_weights().0[j] / default_weights().0[0]);
    }
    let apply = |w: &Weights, c: &Counters| w.cost(c);
    let flat_t: Vec<f64> = real_test.iter().flatten().copied().collect();
    let flat_c: Vec<&Counters> = test_runs[..40].iter().flat_map(|r| r.plans.iter().map(|(_, c)| c)).collect();
    let fit_pred: Vec<f64> = flat_c.iter().map(|c| apply(&real, c)).collect();
    let def_raw: Vec<f64> = flat_c.iter().map(|c| apply(&default_weights(), c)).collect();
    let k = flat_t.iter().sum::<f64>() / def_raw.iter().sum::<f64>();
    let def_pred: Vec<f64> = def_raw.iter().map(|x| x * k).collect();
    println!("on 40 held-out queries: relative error {:.0}% fitted, {:.0}% default (the default scaled by one factor so that only its ratios are judged)", 100.0 * mape(&fit_pred, &flat_t), 100.0 * mape(&def_pred, &flat_t));
    let real_regret = |w: &Weights| -> (f64, f64) {
        let mut ratios = Vec::new();
        for (r, ts) in test_runs[..40].iter().zip(&real_test) {
            let e = optimizer_calibration::model::exact_est(&truth(&db, &r.query));
            let chosen = optimizer_calibration::model::choose(&st, w, &e);
            let at = r.plans.iter().position(|(p, _)| *p == chosen).unwrap();
            ratios.push(ts[at] / ts.iter().cloned().fold(f64::INFINITY, f64::min));
        }
        (ratios.iter().sum::<f64>() / ratios.len() as f64, ratios.iter().cloned().fold(0.0, f64::max))
    };
    let (rf, rf_max) = real_regret(&real);
    let (rd, rd_max) = real_regret(&default_weights());
    println!("real-time regret with exact cardinalities: fitted weights {rf:.2}x mean / {rf_max:.1}x worst; default weights {rd:.2}x mean / {rd_max:.1}x worst");
    println!("(wall-clock numbers vary from run to run and machine to machine; what carries over is that the fitted ratios differ from the textbook defaults)");
    assert!(mape(&fit_pred, &flat_t) < mape(&def_pred, &flat_t));

    // checks the demo stands behind
    assert!(per_query(&fitted) > per_query(&default_weights()));
    let r_fit = regret(&db, &st, &test_runs, &fitted, CardsSource::Exact, &hw);
    let r_def = regret(&db, &st, &test_runs, &default_weights(), CardsSource::Exact, &hw);
    assert!(r_fit.mean < r_def.mean);
    assert!(alpha < 0.5);
    println!("\nall assertions passed");
}
