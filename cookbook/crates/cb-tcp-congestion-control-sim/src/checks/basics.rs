//! Sections 1 to 3: the receiver window caps a flow, slow start doubles per RTT, and NewReno's sawtooth halves the
//! window at each loss.

use crate::BASE_RTT;
use crate::flow::{Algo, Flow};
use crate::report::{plot, simulate};
use crate::sim::{NetCfg, Sim};

pub fn flow_control() -> Vec<String> {
    let mut out = Vec::new();

    // 1. Flow control: the receiver window caps a flow at rwnd/RTT regardless of cwnd.
    let (sim, rep) = simulate(&[(Algo::Reno, 0, 10.0)], 1000, 0.0, 20, 1);
    let want = 10.0 / (BASE_RTT / 1e6);
    out.push(format!(
        "-- 1. flow control: rwnd = 10 packets -> {:.0} pkt/s measured vs rwnd/RTT = {want:.0}; cwnd grew to {:.0} but is not the limit",
        rep.per_flow_pps[0], sim.flows[0].cwnd
    ));
    assert!(
        (rep.per_flow_pps[0] / want - 1.0).abs() < 0.1,
        "throughput must equal rwnd/RTT"
    );
    out
}

pub fn slow_start() -> Vec<String> {
    let mut out = Vec::new();

    // 2. Slow start doubles cwnd every RTT (unbounded buffer, no loss, initial window 2).
    let mut sim = Sim::new(
        NetCfg {
            buffer: 100_000,
            loss: 0.0,
        },
        vec![Flow::new(Algo::Reno, 0, 1e9)],
        1,
    );
    let mut samples = Vec::new();
    for k in 1..=5u64 {
        sim.run_until(((k as f64 + 0.9) * BASE_RTT) as u64);
        samples.push(sim.flows[0].cwnd);
    }
    out.push(format!(
        "-- 2. slow start: cwnd sampled once per RTT = {samples:?}"
    ));
    for w in samples.windows(2) {
        let r = w[1] / w[0];
        assert!(
            (1.7..2.3).contains(&r),
            "slow start must roughly double per RTT, got x{r:.2}"
        );
    }
    out
}

pub fn sawtooth() -> Vec<String> {
    let mut out = Vec::new();

    // 3. AIMD sawtooth: one Reno flow, buffer = 1 BDP.
    let secs = 120;
    let (rsim, rrep) = simulate(&[(Algo::Reno, 0, 1e9)], 40, 0.0, secs, 2);
    let (sim, rep) = simulate(&[(Algo::NewReno, 0, 1e9)], 40, 0.0, secs, 2);
    let f = &sim.flows[0];
    let halvings: Vec<f64> = f
        .loss_events
        .iter()
        .skip(1)
        .map(|&(_, before, after)| after / before)
        .collect();
    out.push(format!(
        "-- 3. NewReno sawtooth (classic Reno on the same run: {} loss events, {} RTO timeouts, util {:.0}%):",
        rsim.flows[0].loss_events.len(),
        rsim.flows[0].timeouts,
        rrep.util * 100.0
    ));
    out.push(format!(
        "   {} loss events ({} timeouts); cwnd after / before each loss: {:?}",
        f.loss_events.len(),
        f.timeouts,
        halvings
            .iter()
            .take(6)
            .map(|x| (x * 100.0).round() / 100.0)
            .collect::<Vec<_>>()
    ));
    assert!(f.loss_events.len() >= 5, "several sawtooth cycles expected");
    let fast: Vec<&f64> = halvings.iter().collect();
    let in_band = fast.iter().filter(|&&&r| (0.4..0.62).contains(&r)).count();
    assert!(
        in_band * 10 >= fast.len() * 8,
        "the window must be about halved at each loss ({in_band}/{})",
        fast.len()
    );
    assert!(
        rep.util > 0.8,
        "a 1-BDP buffer keeps Reno above 80% utilisation: {:.2}",
        rep.util
    );
    // sawtooth shape: trough right after a loss vs peak right before the next one
    let (t0, t1) = (f.loss_events[2].0, f.loss_events[3].0);
    let lo = f
        .trace
        .iter()
        .find(|&&(t, _)| t > t0 + 60_000)
        .map(|x| x.1)
        .unwrap();
    let hi = f
        .trace
        .iter()
        .filter(|&&(t, _)| t < t1)
        .map(|x| x.1)
        .next_back()
        .unwrap();
    out.push(format!(
        "   one cycle: cwnd {lo:.0} -> {hi:.0} (peak/trough {:.2}) over {:.1} s: slow linear climb, sudden halving",
        hi / lo,
        (t1 - t0) as f64 / 1e6
    ));
    assert!(hi > lo + 3.0 && (1.4..2.7).contains(&(hi / lo)));
    let tail: Vec<(u64, f64)> = f
        .trace
        .iter()
        .filter(|&&(t, _)| (5_000_000..30_000_000).contains(&t))
        .map(|&(t, w)| (t - 5_000_000, w))
        .collect();
    out.extend(plot(
        "NewReno (5 s..30 s, startup overshoot cut)",
        &tail,
        25_000_000,
        100,
        10,
    ));
    out
}
