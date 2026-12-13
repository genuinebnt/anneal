//! Section 5: the multi-plan trial against cost-based plans (good and biased statistics) on 500 random workloads.

use std::collections::HashMap;

use super::caching::random_query;
use crate::catalog::{Rng, Sample, T, analyze, gen_db};
use crate::optimizer::{Access, Plan, candidates, execute, optimise};
use crate::query::Query;
use crate::trial::trial;

fn pct(v: &[f64], p: f64) -> f64 {
    let mut s = v.to_vec();
    s.sort_by(|a, b| a.partial_cmp(b).unwrap());
    s[((s.len() - 1) as f64 * p).round() as usize]
}

pub fn section_trial() {
    println!("\n== 5. multi-plan trial vs cost-based plans: 500 random single-table workloads ==");
    let mut db = gen_db(5);
    let mut r = Rng::new(55);
    let qs: Vec<Query> = (0..500).map(|_| random_query(&mut r, 0.0)).collect();
    let good = db.stats[T].clone();
    let bad = analyze(&db.t[T], Sample::Bad);
    let (mut regrets, mut reg_bad, mut reg_good) = (vec![], vec![], vec![]);
    let (mut t_trial, mut t_bad, mut t_good, mut t_best, mut t_seq, mut wins) =
        (0.0, 0.0, 0.0, 0.0, 0.0, HashMap::new());
    for q in &qs {
        let full: Vec<(Access, f64, u64)> = candidates(&db, q)
            .into_iter()
            .map(|a| {
                let (c, w) = execute(
                    &db,
                    q,
                    Plan {
                        access: a,
                        build: T,
                    },
                );
                (a, w, c)
            })
            .collect();
        let best = full.iter().map(|x| x.1).fold(f64::INFINITY, f64::min);
        assert!(
            full.iter().all(|x| x.2 == full[0].2),
            "access paths disagree on the answer"
        );
        let (acc, w, cnt) = trial(&db, q);
        assert_eq!(cnt, full[0].2, "trial winner produced a wrong answer");
        db.stats[T] = bad.clone();
        let wb = execute(&db, q, optimise(&db, q).0).1;
        db.stats[T] = good.clone();
        let wg = execute(&db, q, optimise(&db, q).0).1;
        regrets.push(w / best);
        reg_bad.push(wb / best);
        reg_good.push(wg / best);
        (t_trial, t_bad, t_good, t_best, t_seq) = (
            t_trial + w,
            t_bad + wb,
            t_good + wg,
            t_best + best,
            t_seq + full[0].1,
        );
        *wins.entry(format!("{acc:?}")).or_insert(0) += 1;
    }
    println!(
        "  {:<34} {:>12} {:>10} {:>8} {:>8} {:>8}",
        "strategy", "total work", "vs best", "mean", "p95", "max"
    );
    for (n, tot, rg) in [
        ("hindsight best single plan", t_best, vec![1.0]),
        ("trial (race, 100 results)", t_trial, regrets.clone()),
        ("cost-based, good statistics", t_good, reg_good.clone()),
        ("cost-based, biased statistics", t_bad, reg_bad.clone()),
        ("always sequential scan", t_seq, vec![1.0]),
    ] {
        let mean = rg.iter().sum::<f64>() / rg.len() as f64;
        println!(
            "  {n:<34} {tot:>12.0} {:>9.2}x {mean:>8.2} {:>8.2} {:>8.2}",
            tot / t_best,
            pct(&rg, 0.95),
            pct(&rg, 1.0)
        );
    }
    let mut w: Vec<_> = wins.into_iter().collect();
    w.sort();
    println!("  trial winners: {w:?}");
    let mean = regrets.iter().sum::<f64>() / regrets.len() as f64;
    assert!(
        mean <= 3.0,
        "trial must stay within 3x of the hindsight best on average, got {mean}"
    );
    assert!(
        t_trial < t_bad,
        "the trial must beat cost-based planning from biased statistics"
    );
}
