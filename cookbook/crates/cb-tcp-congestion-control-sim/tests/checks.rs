//! Every experiment of the report, one test each, in the order of the report. The experiments live in `src/checks/`,
//! because the binary runs them too. Each seeds its own simulation, so a test sees exactly the numbers the binary
//! prints; a few are pinned here.

use tcp_congestion_control_sim::checks;

#[test]
fn the_receiver_window_caps_throughput_at_rwnd_over_rtt() {
    let lines = checks::flow_control();
    assert!(lines[0].contains("244 pkt/s measured vs rwnd/RTT = 244"));
}

#[test]
fn slow_start_doubles_the_window_every_round_trip() {
    assert!(checks::slow_start()[0].ends_with("[4.0, 8.0, 16.0, 32.0, 64.0]"));
}

#[test]
fn newreno_halves_its_window_at_each_loss() {
    let lines = checks::sawtooth();
    assert!(lines[0].contains("53 loss events, 2 RTO timeouts"));
    assert!(lines[1].starts_with("   49 loss events (0 timeouts)"));
    assert!(lines[2].contains("cwnd 42 -> 81"));
}

#[test]
fn bufferbloat_hurts_loss_based_algorithms_and_not_bbr() {
    let lines = checks::one_flow_each();
    let row = |s: &str| {
        lines
            .iter()
            .filter(|l| l.starts_with(s))
            .cloned()
            .collect::<Vec<_>>()
    };
    let bbr = row("   BBR ");
    assert_eq!(bbr.len(), 3, "one BBR row per network");
    assert!(
        bbr[1].contains("1.05"),
        "BBR's RTT barely grows in the deep buffer: {}",
        bbr[1]
    );
    assert!(row("   Reno ")[2].starts_with("   Reno        34%"));
}

#[test]
fn equal_flows_share_fairly_and_bbr_crowds_out_newreno() {
    let lines = checks::fairness();
    assert!(
        lines
            .iter()
            .any(|l| l.contains("2 x NewReno: shares [500.0, 500.0] pkt/s, Jain 1.000"))
    );
    assert!(lines.last().unwrap().contains("Jain 0.666"));
}

#[test]
fn reno_follows_the_mathis_law() {
    let lines = checks::mathis();
    assert!(
        lines
            .last()
            .unwrap()
            .contains("= -0.54 (Mathis predicts -0.5)")
    );
}

#[test]
fn the_binary_run_prints_every_section() {
    let mut lines = Vec::new();
    checks::run(&mut |l| lines.push(l.to_string()));
    assert!(lines[0].starts_with("link 1000 pkt/s (10 Mbit/s at 1250 B), base RTT 41 ms"));
    for n in 1..=6 {
        assert!(
            lines.iter().any(|l| l.starts_with(&format!("-- {n}. "))),
            "section {n}"
        );
    }
}
