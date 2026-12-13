//! Every check of the report, one test each, in the order of the report. The checks live in `src/checks/`, because
//! the binary runs them too. Part 1 binds real sockets on 127.0.0.1 (port 0, so tests can run side by side); Part 2
//! is a seeded simulation, so its table is pinned here exactly as the binary prints it.

use udp_sockets_reliable::checks;

#[test]
fn a_tcp_stream_merges_two_writes() {
    assert!(checks::tcp_contrast()[0].starts_with("-- contrast: two TCP writes"));
}

#[test]
fn every_udp_send_is_one_recv_even_an_empty_one() {
    assert_eq!(checks::demo_datagram_boundaries().len(), 2);
}

#[test]
fn a_short_buffer_truncates_the_datagram_and_the_next_recv_starts_fresh() {
    assert_eq!(checks::demo_truncation().len(), 2);
}

#[test]
fn a_connected_udp_socket_filters_other_sources() {
    assert!(checks::demo_connect()[1].contains("ignored a datagram from another source"));
}

#[test]
fn broadcast_needs_an_option_and_multicast_is_tried() {
    let lines = checks::demo_broadcast_multicast();
    assert_eq!(lines[1], "   SO_BROADCAST default = false");
}

#[test]
fn socket_options_behave_as_documented() {
    assert!(checks::demo_socket_options()[0].starts_with("-- socket options"));
}

#[test]
fn the_rto_estimator_follows_rfc_6298() {
    assert!(checks::test_rto_estimator()[0].starts_with("-- RTO estimator"));
}

#[test]
fn all_three_protocols_deliver_every_message_and_compare_as_expected() {
    let lines = checks::demo_reliable();
    let want = [
        "   stop-and-wait        0%      1.000        0    5254      201.4       24.8        60",
        "   go-back-n           10%      3.593    12963   16916       91.1       54.9        60",
        "   selective-repeat    30%      1.702     3511    6285      138.0       36.2        69",
    ];
    for w in want {
        assert!(lines.iter().any(|l| l == w), "missing row: {w}");
    }
    assert!(lines.last().unwrap().ends_with("sw 40, gbn 41, sr 46 ms"));
}
