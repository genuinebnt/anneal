//! The queueing and load-testing checks: M/M/c against theory and Little's law, coordinated omission and what
//! back-filling recovers, and the closed-loop, open-loop and knee curves.

use crate::Rng;
use crate::instruments::{Sketch, exact_quantile};
use crate::queueing::{
    INTERVAL, Job, STALL_FROM, STALL_TO, area_in_system, closed_loop, closed_users, erlang_c, knee,
    mmc_mean_sojourn, open_loop, poisson_arrivals, serve_fcfs, sketch_of,
};

pub fn queueing_test() {
    assert!(
        (erlang_c(1, 0.7) - 0.7).abs() < 1e-12,
        "for one server P(wait) = utilisation"
    );
    assert!(
        (erlang_c(2, 1.0) - 1.0 / 3.0).abs() < 1e-12,
        "textbook value"
    );
    assert!(
        (mmc_mean_sojourn(1, 80.0, 100.0) - 0.05).abs() < 1e-12,
        "M/M/1: 1/(mu - lambda)"
    );
    println!(
        "  {:<22}{:>8}{:>14}{:>14}{:>10}",
        "system", "rho", "W theory ms", "W sim ms", "diff"
    );
    let mu = 100.0; // per server per second: mean service 10 ms
    for (c, rho) in [(1u32, 0.5), (1, 0.8), (4, 0.7), (4, 0.9), (16, 0.8)] {
        let lambda = rho * f64::from(c) * mu;
        let mut r = Rng(100 + u64::from(c) + (rho * 10.0) as u64);
        let arrivals = poisson_arrivals(1_000_000, lambda, &mut r);
        let jobs = serve_fcfs(&arrivals, c as usize, |_, _| r.exponential(1e6 / mu) as u64);
        let total: u64 = jobs.iter().map(|j| j.end - j.arrival).sum();
        let w = total as f64 / jobs.len() as f64 / 1e6;
        let theory = mmc_mean_sojourn(c, lambda, mu);
        let diff = (w - theory).abs() / theory;
        println!(
            "  M/M/{c:<18}{rho:>8.2}{:>14.3}{:>14.3}{:>9.1}%",
            theory * 1e3,
            w * 1e3,
            diff * 100.0
        );
        assert!(diff < 0.05, "simulation disagrees with theory by {diff}");
        if c == 1 {
            let mut s: Vec<f64> = jobs
                .iter()
                .map(|j| (j.end - j.arrival) as f64 / 1e6)
                .collect();
            s.sort_by(f64::total_cmp);
            let p99 = 100.0_f64.ln() / (mu - lambda); // sojourn is exponential(mu - lambda)
            assert!((exact_quantile(&s, 0.99) - p99).abs() / p99 < 0.08);
        }
        // Little, exactly: over a window that starts and ends empty, area under N(t) IS the sum of sojourn times
        let end = jobs.iter().map(|j| j.end).max().unwrap();
        assert_eq!(area_in_system(&jobs, 0, end), total);
        // Little, statistically: a window cut out of the middle, using only arrivals inside it
        let (from, to) = (end / 4, end * 3 / 4);
        let inside: Vec<&Job> = jobs
            .iter()
            .filter(|j| (from..to).contains(&j.arrival))
            .collect();
        let l = area_in_system(&jobs, from, to) as f64 / (to - from) as f64;
        let rate = inside.len() as f64 / (to - from) as f64;
        let mean_w = inside
            .iter()
            .map(|j| (j.end - j.arrival) as f64)
            .sum::<f64>()
            / inside.len() as f64;
        assert!(
            (l - rate * mean_w).abs() / l < 0.01,
            "L={l} lambda*W={}",
            rate * mean_w
        );
    }
    println!("  Little's law: exact on empty-to-empty windows, within 1% on mid-run windows");
}

pub fn coordinated_omission_test() {
    for service in [100u64, 1_000] {
        let (closed, open) = (closed_loop(service), open_loop(service));
        let truth = sketch_of(&open, None);
        let naive = sketch_of(&closed, None);
        let fixed = sketch_of(&closed, Some(INTERVAL));
        println!("  normal service time {:.1} ms", service as f64 / 1000.0);
        println!(
            "    {:<28}{:>9}{:>12}{:>12}{:>12}",
            "recording", "samples", "p98 ms", "p99 ms", "p99.9 ms"
        );
        for (name, s) in [
            ("open loop (what users see)", &truth),
            ("closed loop, naive", &naive),
            ("closed loop, corrected", &fixed),
        ] {
            let q = |q| s.quantile(q).unwrap() / 1000.0;
            println!(
                "    {name:<28}{:>9}{:>12.1}{:>12.1}{:>12.1}",
                s.count,
                q(0.98),
                q(0.99),
                q(0.999)
            );
        }
        let slow = |v: &[u64]| v.iter().filter(|&&l| l > 100_000).count();
        assert_eq!(
            slow(&closed),
            1,
            "the closed-loop tester saw the 2 s stall as ONE slow request"
        );
        assert!(
            slow(&open) > 150,
            "on schedule, the stall delays about 2% of all requests"
        );
        assert!(
            naive.quantile(0.999).unwrap() <= service as f64 * 1.02,
            "naive p99.9 claims the normal service time"
        );
        assert!(
            (fixed.count as i64 - truth.count as i64).abs() <= 200,
            "back-filling restores roughly the missing samples"
        );
        // THE PREDICTION. With j samples slower than the quantile, in a stall of length D:
        //   truth     : the j-th request queued behind the stall waits D - j (interval - service), because the backlog is still draining;
        //   corrected : back-filling pretends the j-th missing request waits D - j interval (it knows nothing about draining).
        // So the correction errs LOW, by about j x service: negligible when service << interval, visible otherwise.
        let stall = (STALL_TO - STALL_FROM) as f64;
        for q in [0.99, 0.995, 0.999] {
            let (t, c) = (truth.quantile(q).unwrap(), fixed.quantile(q).unwrap());
            let above = |s: &Sketch| s.count as f64 - (q * s.count as f64).ceil();
            let predicted_truth = stall - above(&truth) * (INTERVAL - service) as f64;
            let predicted_fixed = stall - above(&fixed) * INTERVAL as f64;
            assert!(
                (t - predicted_truth).abs() / predicted_truth < 0.03,
                "q={q}: truth {t} predicted {predicted_truth}"
            );
            assert!(
                (c - predicted_fixed).abs() / predicted_fixed < 0.03,
                "q={q}: corrected {c} predicted {predicted_fixed}"
            );
            assert!(
                c <= t * 1.02,
                "the correction must not overstate the tail here: {c} vs {t}"
            );
            if service == 100 {
                assert!(
                    (c - t).abs() / t < 0.03,
                    "fast drain: the corrected tail recovers the planted one, q={q}: {c} vs {t}"
                );
            }
        }
        if service == 1_000 {
            let (t, c) = (truth.quantile(0.98).unwrap(), fixed.quantile(0.98).unwrap());
            assert!(
                t > 100_000.0 && c < 2_000.0,
                "near the EDGE of the affected population the estimate can be completely wrong: {c} vs {t}"
            );
        }
    }
    println!(
        "  correction recovers the far tail when the backlog drains fast; it errs low otherwise. An open-loop generator has no such bias."
    );
}

pub fn load_curve_test() {
    // closed loop: throughput saturates at 1/service and latency grows only linearly with users: it can never "blow up"
    let (think, service) = (100_000.0, 10_000.0);
    let mut previous = 0.0;
    for users in [1usize, 5, 20, 100, 400] {
        let (x, w) = closed_users(users, think, service, 200_000);
        // interactive response time law (Little over users, think time included): N = X (W + Z)
        assert!((x * (w + think / 1e6) - users as f64).abs() / (users as f64) < 0.03);
        assert!(x <= 101.0 && x >= previous * 0.99, "throughput {x}");
        previous = x;
        if users == 400 {
            assert!(x > 98.0 && (w - (400.0 / x - 0.1)).abs() < 0.1);
        }
    }
    // open loop: sweep offered load and watch p99
    let mut curve = vec![];
    println!(
        "  {:>10}{:>12}{:>16}",
        "offered/s", "p99 ms", "theory p99 ms"
    );
    for lambda in [
        10.0, 20.0, 30.0, 40.0, 50.0, 60.0, 70.0, 80.0, 85.0, 90.0, 95.0,
    ] {
        let mut r = Rng(lambda as u64);
        let arrivals = poisson_arrivals(300_000, lambda, &mut r);
        let jobs = serve_fcfs(&arrivals, 1, |_, _| r.exponential(10_000.0) as u64);
        let s = sketch_of(
            &jobs
                .iter()
                .map(|j| (j.end - j.arrival).max(1))
                .collect::<Vec<_>>(),
            None,
        );
        let p99 = s.quantile(0.99).unwrap() / 1000.0;
        println!(
            "  {lambda:>10.0}{p99:>12.1}{:>16.1}",
            100.0_f64.ln() / (100.0 - lambda) * 1000.0
        );
        curve.push((lambda, p99));
    }
    assert!(
        curve.windows(2).all(|w| w[1].1 > w[0].1 * 0.97),
        "p99 rises with load"
    );
    let k = curve[knee(&curve)].0;
    let short = curve[knee(&curve[..8])].0;
    assert!((70.0..=90.0).contains(&k), "knee at {k}");
    assert!(
        short < k,
        "the 'knee' moves when you change the swept range: {short} vs {k}"
    );
    let slo_capacity = curve.iter().take_while(|p| p.1 <= 200.0).last().unwrap().0;
    assert!((70.0..=80.0).contains(&slo_capacity), "{slo_capacity}");
    println!(
        "  knee: {k}/s on the full sweep, {short}/s on a sweep that stops at 80/s. Prefer an SLO: p99 <= 200 ms holds up to {slo_capacity}/s"
    );
}
