//! Sections 5 and 6: competing flows share the link (Jain's index), and Reno's throughput follows Mathis' law.

use crate::BASE_RTT;
use crate::flow::Algo;
use crate::report::simulate;

pub fn fairness() -> Vec<String> {
    let mut out = Vec::new();

    // 5. Fairness among competing equal-RTT flows (Jain's index over the second half of the run).
    out.push("-- 5. fairness, 120 s, buffer 40".to_string());
    for n in 2..=4usize {
        let flows: Vec<(Algo, u64, f64)> = (0..n)
            .map(|i| (Algo::NewReno, i as u64 * 300_000, 1e9))
            .collect();
        let (_, r) = simulate(&flows, 40, 0.0, 120, 4);
        out.push(format!(
            "   {n} x NewReno: shares {:?} pkt/s, Jain {:.3}, utilisation {:.0}%",
            r.per_flow_pps.iter().map(|x| x.round()).collect::<Vec<_>>(),
            r.jain,
            r.util * 100.0
        ));
        assert!(
            r.jain > 0.9,
            "equal-RTT AIMD flows converge to near-equal shares: Jain {:.3}",
            r.jain
        );
        let mean = r.per_flow_pps.iter().sum::<f64>() / n as f64;
        assert!(
            r.per_flow_pps.iter().all(|&x| (x / mean - 1.0).abs() < 0.4),
            "every share within 40% of the mean"
        );
    }
    for (name, mix) in [
        ("2 x CUBIC", vec![Algo::Cubic, Algo::Cubic]),
        ("2 x BBR", vec![Algo::Bbr, Algo::Bbr]),
        ("CUBIC vs NewReno", vec![Algo::Cubic, Algo::NewReno]),
        ("BBR vs NewReno", vec![Algo::Bbr, Algo::NewReno]),
    ] {
        let flows: Vec<(Algo, u64, f64)> = mix
            .iter()
            .enumerate()
            .map(|(i, &a)| (a, i as u64 * 300_000, 1e9))
            .collect();
        let (_, r) = simulate(&flows, 40, 0.0, 120, 4);
        out.push(format!(
            "   {name:<17} shares {:?} pkt/s, Jain {:.3}",
            r.per_flow_pps.iter().map(|x| x.round()).collect::<Vec<_>>(),
            r.jain
        ));
    }
    out
}

pub fn mathis() -> Vec<String> {
    let mut out = Vec::new();

    // 6. Mathis law: throughput ~ (MSS/RTT) * sqrt(3/2) / sqrt(p) for random loss p (no queue loss: huge buffer).
    out.push(
        "-- 6. Reno throughput vs random loss p (Mathis: rate = 1.22 / (RTT sqrt(p)))".to_string(),
    );
    let mut pts = Vec::new();
    for p in [0.002, 0.005, 0.01, 0.02, 0.04] {
        let (_, r) = simulate(&[(Algo::Reno, 0, 1e9)], 100_000, p, 300, 5);
        let rate = r.per_flow_pps[0];
        let pred = 1.22 / (BASE_RTT / 1e6) / f64::sqrt(p);
        out.push(format!(
            "   p={p:<6} measured {rate:>6.1} pkt/s, Mathis {pred:>6.1}  (ratio {:.2})",
            rate / pred
        ));
        assert!(
            rate / pred > 0.5 && rate / pred < 1.5,
            "within a loose factor of the Mathis prediction"
        );
        pts.push((p.ln(), rate.ln()));
    }
    let n = pts.len() as f64;
    let (sx, sy) = pts.iter().fold((0.0, 0.0), |a, p| (a.0 + p.0, a.1 + p.1));
    let slope = (n * pts.iter().map(|p| p.0 * p.1).sum::<f64>() - sx * sy)
        / (n * pts.iter().map(|p| p.0 * p.0).sum::<f64>() - sx * sx);
    out.push(format!(
        "   log-log slope of throughput vs p = {slope:.2} (Mathis predicts -0.5)"
    ));
    assert!((-0.7..-0.35).contains(&slope));
    out
}
