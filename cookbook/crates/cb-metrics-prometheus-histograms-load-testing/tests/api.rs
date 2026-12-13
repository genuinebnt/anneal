//! The public API, used the way a reader would use it: instrument a request path, expose it in the Prometheus text
//! format and read it back, and ask the queueing formulas what to expect.

use metrics_prometheus_histograms_load_testing::{
    Gauge, Histogram, Registry, Sketch, erlang_c, expose_histogram, increase, mmc_mean_sojourn,
    parse_exposition, serve_fcfs,
};

#[test]
fn a_counter_handle_shows_up_in_the_exposition() {
    let reg = Registry::new(10);
    let ok = reg.counter("http_requests_total", "requests", &[("code", "200")]);
    ok.add(3);
    reg.counter("http_requests_total", "requests", &[("code", "200")])
        .add(1);
    assert_eq!(ok.get(), 4, "the same label set is the same series");
    assert!(
        reg.expose()
            .contains("http_requests_total{code=\"200\"} 4\n")
    );
}

#[test]
fn histogram_lines_parse_back_to_the_counts() {
    let h = Histogram::linear(1.0, 1.0, 2);
    [0.5, 1.5, 9.0].into_iter().for_each(|v| h.observe(v));
    assert_eq!(h.cumulative(), [1, 2, 3]);
    let parsed = parse_exposition(&expose_histogram("t", "time", &h));
    assert_eq!(parsed[&("t_count".to_string(), vec![])], 3.0);
    assert_eq!(parsed[&("t_sum".to_string(), vec![])], 11.0);
}

#[test]
fn merged_sketches_answer_within_one_percent() {
    let (mut a, mut b) = (Sketch::new(0.01), Sketch::new(0.01));
    (1..=500).for_each(|v| a.record(f64::from(v)));
    (501..=1000).for_each(|v| b.record(f64::from(v)));
    a.merge(&b);
    let p90 = a.quantile(0.9).unwrap();
    assert!((p90 - 900.0).abs() <= 9.0, "{p90}");
}

#[test]
fn gauges_move_both_ways_and_counters_survive_a_restart_in_increase() {
    let g = Gauge::default();
    g.set(2.5);
    g.add(-1.0);
    assert_eq!(g.get(), 1.5);
    assert_eq!(increase(&[5, 9, 2]), 4 + 2);
}

#[test]
fn one_server_queue_by_hand_and_by_formula() {
    let jobs = serve_fcfs(&[0, 1, 2], 1, |_, _| 10);
    let waits: Vec<u64> = jobs.iter().map(|j| j.start - j.arrival).collect();
    assert_eq!(waits, [0, 9, 18], "each job waits for the one before it");
    assert!((erlang_c(1, 0.5) - 0.5).abs() < 1e-12);
    assert!((mmc_mean_sojourn(1, 50.0, 100.0) - 0.02).abs() < 1e-12);
}
