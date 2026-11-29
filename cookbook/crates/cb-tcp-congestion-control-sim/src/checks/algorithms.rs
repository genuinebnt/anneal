//! Section 4: one flow of each algorithm through a 1-BDP buffer, a 10-BDP buffer (bufferbloat) and 1% random loss, then
//! their cwnd traces.

use crate::flow::Algo;
use crate::report::{plot, simulate};

pub fn one_flow_each() -> Vec<String> {
    let mut out = Vec::new();

    // 4. All algorithms, single flow, buffer = 1 BDP, then bloated 10 BDP, then 1% random loss.
    out.push("-- 4. one flow per algorithm, 60 s".to_string());
    for (label, buffer, loss) in [
        ("buffer 40 (1 BDP)", 40usize, 0.0),
        ("buffer 400 (10 BDP, bufferbloat)", 400, 0.0),
        ("buffer 40 + 1% random loss", 40, 0.01),
    ] {
        out.push(format!("   [{label}]"));
        out.push(format!(
            "   {:<8}{:>7}{:>9}{:>8}{:>10}{:>8}{:>9}{:>9}",
            "algo", "util", "avg q", "max q", "RTT x", "loss %", "RTOs", "fast-rec"
        ));
        for a in [Algo::Reno, Algo::NewReno, Algo::Cubic, Algo::Bbr] {
            let (_, r) = simulate(&[(a, 0, 1e9)], buffer, loss, 60, 3);
            out.push(format!(
                "   {:<8}{:>6.0}%{:>9.1}{:>8}{:>10.2}{:>8.2}{:>9}{:>9}",
                a.name(),
                r.util * 100.0,
                r.avg_q,
                r.max_q,
                r.rtt_infl,
                r.loss * 100.0,
                r.timeouts,
                r.fast_rec
            ));
            if loss == 0.0 && buffer == 400 && a == Algo::Reno {
                assert!(
                    r.rtt_infl > 2.0,
                    "a deep drop-tail buffer inflates Reno's RTT (bufferbloat): x{:.2}",
                    r.rtt_infl
                );
            }
            if loss == 0.0 && buffer == 400 && a == Algo::Bbr {
                assert!(
                    r.rtt_infl < 2.0 && r.util > 0.8,
                    "BBR keeps the queue short with the link busy: util {:.2}, RTT x{:.2}",
                    r.util,
                    r.rtt_infl
                );
            }
            if loss > 0.0 && a == Algo::Bbr {
                assert!(r.util > 0.8, "BBR ignores random loss: util {:.2}", r.util);
            }
            if loss > 0.0 && a == Algo::Reno {
                assert!(
                    r.util < 0.5,
                    "loss-based Reno collapses under random loss: util {:.2}",
                    r.util
                );
            }
        }
    }
    out.push("   cwnd traces (60 s, one flow each, buffer 40):".to_string());
    for a in [Algo::NewReno, Algo::Cubic, Algo::Bbr] {
        let (sim, _) = simulate(&[(a, 0, 1e9)], 40, 0.0, 60, 3);
        out.extend(plot(a.name(), &sim.flows[0].trace, 60_000_000, 100, 8));
    }
    out
}
