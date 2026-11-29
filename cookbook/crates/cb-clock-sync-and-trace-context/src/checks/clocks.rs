//! The clock checks: Cristian and NTP on 5000 random exchanges (error is half the asymmetry, never more than
//! delay/2), two worlds that give the same timestamps, the min-delay clock filter, Berkeley with a faulty clock,
//! and stepping against slewing.

use crate::Rng;
use crate::clocks::{SoftClock, berkeley_round, cristian_exchange, ntp_exchange};

pub fn demo_cristian_and_ntp() {
    let mut rng = Rng::new(11);
    let min_delay = 300;
    let mut worst_ratio: f64 = 0.0;
    for _ in 0..5000 {
        let (co, so) = (
            rng.irange(-5_000_000, 5_000_000),
            rng.irange(-5_000_000, 5_000_000),
        );
        let (d1, d2) = (rng.irange(min_delay, 20_000), rng.irange(min_delay, 20_000));
        let o = so - co;

        // Cristian: error = (d1 - d2)/2 exactly, and |error| <= RTT/2 - min_delay.
        let est2 = cristian_exchange(co, so, d1, d2);
        assert_eq!(est2 - 2 * o, d1 - d2);
        assert!((est2 - 2 * o).abs() <= (d1 + d2) - 2 * min_delay);

        // NTP with processing time: p cancels; error is half the asymmetry; |error| <= delay/2.
        let p = rng.irange(0, 3_000);
        let (theta2, delta) = ntp_exchange(co, so, d1, d2, p);
        assert_eq!(delta, d1 + d2, "processing time is excluded from the delay");
        assert_eq!(theta2 - 2 * o, d1 - d2, "error = (d_req - d_resp)/2");
        assert!((theta2 - 2 * o).abs() <= delta);
        worst_ratio = worst_ratio.max((theta2 - 2 * o).abs() as f64 / delta as f64);
    }
    println!(
        "Cristian + NTP: 5000 random exchanges, error == half the asymmetry, never above delay/2 (worst ratio {worst_ratio:.3} of the bound)"
    );

    // Indistinguishable worlds: same four timestamps up to the asymmetry, different true offsets.
    let a = ntp_exchange(0, 0, 1_000, 9_000, 0); // symmetric offset 0, request fast, response slow
    let b = ntp_exchange(0, -4_000, 5_000, 5_000, 0); // true offset -4 ms, symmetric network
    assert_eq!(
        a, b,
        "identical (offset, delay): asymmetry cannot be seen from the timestamps"
    );
    println!(
        "  asymmetric 1ms/9ms path with offset 0 looks identical to a symmetric path with offset -4ms (theta*2 = {})",
        a.0
    );

    // NTP clock filter: keep the lowest-delay of 8 samples.
    let (mut single, mut filtered) = (0i64, 0i64);
    let trials = 2000;
    for _ in 0..trials {
        let so = rng.irange(-1_000_000, 1_000_000);
        let mut best: Option<(i64, i64)> = None;
        for i in 0..8 {
            // Queueing delay is mostly one-sided and bursty: large delay <=> large asymmetry.
            let (d1, d2) = (rng.irange(500, 30_000), rng.irange(500, 30_000));
            let (t2x, delta) = ntp_exchange(0, so, d1, d2, 100);
            if i == 0 {
                single += (t2x - 2 * so).abs();
            }
            if best.is_none_or(|b| delta < b.1) {
                best = Some((t2x, delta));
            }
        }
        filtered += (best.unwrap().0 - 2 * so).abs();
    }
    println!(
        "  clock filter: mean |error| single sample {:.0} us vs min-delay of 8 {:.0} us",
        single as f64 / trials as f64 / 2.0,
        filtered as f64 / trials as f64 / 2.0
    );
    assert!(
        filtered * 10 < single * 8,
        "min-delay selection should clearly beat a single sample"
    );
}

pub fn demo_berkeley() {
    let mut rng = Rng::new(21);
    for trial in 0..1000 {
        let n = rng.range(4, 8) as usize;
        let mut offs: Vec<i64> = (0..n)
            .map(|i| {
                if i == 0 {
                    0
                } else {
                    rng.irange(-30_000, 30_000)
                }
            })
            .collect();
        let bad = 1 + rng.next() as usize % (n - 1);
        offs[bad] = if rng.chance(50) {
            5_000_000
        } else {
            -3_000_000
        }; // wildly wrong clock
        let truth: Vec<i64> = offs
            .iter()
            .enumerate()
            .filter(|(i, _)| *i != bad)
            .map(|(_, o)| *o)
            .collect();
        let true_avg = truth.iter().sum::<i64>() / truth.len() as i64;
        let (robust, naive, spread, after) = berkeley_round(&offs, &mut rng, 200_000);
        assert!(
            (robust - true_avg).abs() <= 2_200,
            "trial {trial}: outlier must not move the average"
        );
        assert!(
            (naive - true_avg).abs() > 100_000,
            "the naive mean IS wrecked by the outlier"
        );
        assert!(
            spread <= 4_500,
            "after one round everybody (even the faulty clock) agrees within measurement error, got {spread}"
        );
        assert!(after.iter().all(|a| (a - robust).abs() <= 2_200));
    }
    println!(
        "Berkeley: 1000 rounds, 1 faulty clock (+5s / -3s): robust average within 2.2 ms of the good clocks' mean, naive mean off by >100 ms, all nodes within 4.5 ms afterwards"
    );
}

pub fn demo_step_vs_slew() {
    // Clock is 100 ms fast. Step: instant, but time goes backwards.
    let dt = 1_000.0; // 1 ms of true time
    let mut c = SoftClock {
        local: 100_000.0,
        drift_ppm: 0.0,
        pending: 0.0,
    };
    let mut backwards = 0;
    for tick in 0..20_000 {
        let before = c.local;
        if tick == 10_000 {
            c.local -= 100_000.0; // STEP
        }
        c.tick(dt);
        if c.local < before {
            backwards += 1;
        }
    }
    assert_eq!(backwards, 1);
    println!(
        "step: clock 100 ms fast corrected instantly -> time went backwards {backwards} time(s)"
    );

    // Slew: same error, never backwards, converges in offset / 500ppm = 200 s.
    let mut c = SoftClock {
        local: 100_000.0,
        drift_ppm: 0.0,
        pending: -100_000.0,
    };
    let mut t_true = 0.0;
    let mut converged_at = None;
    let mut non_monotonic = 0;
    for _ in 0..400_000 {
        let before = c.local;
        c.tick(dt);
        t_true += dt;
        if c.local <= before {
            non_monotonic += 1;
        }
        if converged_at.is_none() && (c.local - t_true).abs() < 1.0 {
            converged_at = Some(t_true / 1e6);
        }
    }
    let at = converged_at.expect("slew converges");
    assert_eq!(non_monotonic, 0);
    assert!(
        (at - 200.0).abs() < 0.1,
        "100 ms / 500 ppm = 200 s, got {at}"
    );
    println!(
        "slew: same 100 ms error removed monotonically, converged after {at:.1} s (= 100 ms / 500 ppm)"
    );

    // One hour with 50 ppm drift, NTP-like poll every 64 s with +-1 ms measurement error, slew-only corrections.
    let mut rng = Rng::new(5);
    let step = 100_000.0; // 100 ms ticks
    let (mut synced, mut free) = (
        SoftClock {
            local: 0.0,
            drift_ppm: 50.0,
            pending: 0.0,
        },
        SoftClock {
            local: 0.0,
            drift_ppm: 50.0,
            pending: 0.0,
        },
    );
    let (mut t, mut max_err, mut last_local) = (0.0f64, 0.0f64, 0.0f64);
    let mut next_poll = 64e6;
    while t < 3600e6 {
        synced.tick(step);
        free.tick(step);
        t += step;
        assert!(synced.local > last_local, "slewed clock stays monotonic");
        last_local = synced.local;
        if t >= next_poll {
            let noise = rng.irange(-1000, 1000) as f64;
            // Replace (not add to) the schedule: the new measurement already reflects what was slewed so far.
            synced.pending = -((synced.local - t) + noise);
            next_poll += 64e6;
        }
        if t > 300e6 {
            max_err = max_err.max((synced.local - t).abs());
        }
    }
    let free_err = (free.local - t).abs();
    println!(
        "one hour at 50 ppm drift: free-running error {:.1} ms, polled+slewed max error {:.2} ms",
        free_err / 1e3,
        max_err / 1e3
    );
    assert!(free_err > 150_000.0);
    assert!(max_err < 6_000.0);
}
