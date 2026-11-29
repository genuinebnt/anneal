//! Part 2's checks: the RTO estimator against RFC 6298, then the three protocols at 0, 10 and 30% loss, compared.

use crate::channel::ChanCfg;
use crate::harness::{RunResult, run_protocol};
use crate::rto::Rto;

pub fn test_rto_estimator() -> Vec<String> {
    let mut out = Vec::new();
    // RFC 6298 (2.2): first sample R -> SRTT=R, RTTVAR=R/2, RTO=SRTT+4*RTTVAR = 3R.
    let mut r = Rto::new(1000.0, 1.0, 60_000.0);
    r.sample(100.0);
    assert_eq!((r.srtt.unwrap(), r.rttvar, r.rto), (100.0, 50.0, 300.0));
    // Constant RTT: variance decays towards 0 and SRTT stays at R, so RTO converges to ~R.
    for _ in 0..200 {
        r.sample(100.0);
    }
    assert!(
        (r.srtt.unwrap() - 100.0).abs() < 1e-9 && r.rttvar < 1e-6 && (r.rto - 101.0).abs() < 0.01,
        "rto={}",
        r.rto
    );
    // Exponential backoff doubles per timeout; a fresh (valid) sample clears it.
    let base = r.current();
    r.on_timeout();
    r.on_timeout();
    r.on_timeout();
    assert_eq!(r.current(), base * 8);
    r.sample(100.0);
    assert_eq!(r.current(), base);
    // An RTT jump raises SRTT slowly (1/8) but RTTVAR immediately, so RTO reacts at once.
    let before = r.rto;
    r.sample(300.0);
    assert!(r.rto > before + 100.0 && r.srtt.unwrap() < 130.0);
    out.push("-- RTO estimator: first sample gives RTO = 3R; backoff x2 per timeout (x8 after 3); a variance spike lifts RTO at once".to_string());
    out
}

pub fn demo_reliable() -> Vec<String> {
    let mut out = Vec::new();
    out.push("-- reliable transport over a simulated channel: 5000 messages, window 16, delay 20 ms each way, 1000 pkt/s link, 5% duplication and reordering".to_string());
    out.extend(test_rto_estimator());
    const N: u32 = 5000;
    let protos = ["stop-and-wait", "go-back-n", "selective-repeat"];
    let mut at30: Vec<RunResult> = Vec::new();
    out.push(format!(
        "   {:<17}{:>6}{:>11}{:>9}{:>8}{:>11}{:>11}{:>10}",
        "protocol", "loss", "tx/msg", "retx", "acks", "virt sec", "msgs/sec", "RTO ms"
    ));
    for (li, loss) in [0.0, 0.1, 0.3].into_iter().enumerate() {
        let cfg = ChanCfg {
            loss,
            dup: 0.05,
            base_delay: 20,
            reorder: 0.05,
        };
        for (pi, p) in protos.iter().enumerate() {
            let r = run_protocol(p, N, cfg, 0xC0FFEE + (li * 10 + pi) as u64);
            let secs = r.ticks as f64 / 1000.0;
            out.push(format!(
                "   {:<17}{:>5.0}%{:>11.3}{:>9}{:>8}{:>11.1}{:>11.1}{:>10}",
                r.name,
                loss * 100.0,
                r.data_tx as f64 / N as f64,
                r.retx,
                r.acks,
                secs,
                N as f64 / secs,
                r.final_rto
            ));
            if loss == 0.3 {
                at30.push(r);
            }
        }
    }
    let (sw, gbn, sr) = (&at30[0], &at30[1], &at30[2]);
    // Efficiency at 30% loss: SR retransmits only what was lost; GBN resends the window; SW is just slow.
    let txm = |r: &RunResult| r.data_tx as f64 / N as f64;
    assert!(txm(sr) < txm(gbn), "SR sends fewer packets than GBN");
    assert!(
        txm(sr) < 2.0,
        "SR near the theoretical 1/(1-p) = 1.43 (+ spurious): got {}",
        txm(sr)
    );
    assert!(
        sr.ticks < gbn.ticks && gbn.ticks < sw.ticks,
        "throughput order SR > GBN > stop-and-wait"
    );
    assert!(
        sw.ticks > 5 * sr.ticks,
        "windowing buys a large speed-up over stop-and-wait"
    );
    out.push(format!(
        "   at 30% loss: SR {:.2} tx/msg vs GBN {:.2} vs SW {:.2} (theory: SR 1/(1-p) = {:.2} data packets/msg, SW 1/(1-p)^2 = 2.04 because the ack must survive too); SR is {:.1}x faster than SW",
        txm(sr),
        txm(gbn),
        txm(sw),
        1.0 / 0.7,
        sw.ticks as f64 / sr.ticks as f64
    ));
    out.push(format!(
        "   SRTT converged near the true round trip (40..50 ms): sw {:.0}, gbn {:.0}, sr {:.0} ms",
        sw.srtt, gbn.srtt, sr.srtt
    ));
    for r in [sw, gbn, sr] {
        assert!(
            r.srtt > 35.0 && r.srtt < 120.0,
            "{} srtt {}",
            r.name,
            r.srtt
        );
        assert!(r.fwd_dropped > 0);
    }
    out
}
