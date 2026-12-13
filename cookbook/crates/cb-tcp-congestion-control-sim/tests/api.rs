//! The public API, used the way a reader would use it: pick algorithms and a network, run, read the report.

use tcp_congestion_control_sim::{Algo, BASE_RTT, LINK_PPS, jain, plot, simulate};

#[test]
fn a_single_flow_fills_a_one_bdp_buffer_link() {
    let (_, r) = simulate(&[(Algo::Cubic, 0, 1e9)], 40, 0.0, 20, 9);
    assert_eq!(r.algo, "CUBIC");
    assert!(r.util > 0.9, "util {:.2}", r.util);
    assert!(r.max_q <= 40);
    assert!(r.rtt_infl >= 1.0);
}

#[test]
fn the_same_seed_gives_the_same_report() {
    let run = || {
        simulate(
            &[(Algo::Reno, 0, 1e9), (Algo::Bbr, 100_000, 1e9)],
            40,
            0.005,
            10,
            3,
        )
        .1
    };
    let (a, b) = (run(), run());
    assert_eq!(a.per_flow_pps, b.per_flow_pps);
    assert_eq!((a.timeouts, a.fast_rec), (b.timeouts, b.fast_rec));
    assert_eq!(a.jain, jain(&a.per_flow_pps));
}

#[test]
fn a_small_receiver_window_limits_any_algorithm() {
    for a in [Algo::Reno, Algo::NewReno, Algo::Cubic] {
        let (_, r) = simulate(&[(a, 0, 5.0)], 1000, 0.0, 10, 1);
        let cap = 5.0 / (BASE_RTT / 1e6);
        assert!(
            r.per_flow_pps[0] <= cap * 1.05,
            "{}: {}",
            a.name(),
            r.per_flow_pps[0]
        );
        assert!(r.per_flow_pps[0] < LINK_PPS / 2.0);
    }
}

#[test]
fn plot_draws_a_trace_as_text() {
    let trace: Vec<(u64, f64)> = (0..100).map(|i| (i * 10_000, (i % 20) as f64)).collect();
    let lines = plot("saw", &trace, 1_000_000, 50, 5);
    assert!(lines[0].starts_with("   saw: cwnd in packets"));
    assert_eq!(lines.len(), 7);
}
