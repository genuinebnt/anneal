//! Every self-check of the capstone, one test each. The checks live in `src/checks/`, because the demo binary runs them
//! too before it prints its report. Each returns the lines it would print; a failed check panics, which fails its test.
//!
//! The binary runs the checks one after another on a multi-threaded runtime, so each socket test here uses one too.

use mini_redis::checks::{self, Report};

fn said(report: &Report, words: &str) {
    assert!(
        report.iter().any(|l| l.contains(words)),
        "the report should say {words:?}: {report:#?}"
    );
}

#[test]
fn glob_matcher_agrees_with_a_slow_reference() {
    said(&checks::t_glob(), "60k fuzz");
}

#[test]
fn skip_list_agrees_with_a_sorted_vec() {
    said(&checks::t_skiplist(), "spans verified");
}

#[test]
fn resp_parser_round_trips_and_rejects_hostile_input() {
    said(&checks::t_resp_parser(), "8 hostile inputs rejected");
}

#[test]
fn every_regression_check_passes() {
    said(&checks::t_regressions(), "20 regression checks pass");
}

#[tokio::test(flavor = "multi_thread")]
async fn shutdown_reports_a_failed_fsync() {
    assert!(checks::t_server_shutdown_failure().await.is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn golden_transcripts_are_byte_exact() {
    said(&checks::t_golden().await, "9 families");
}

#[tokio::test(flavor = "multi_thread")]
async fn protocol_errors_inline_commands_and_partial_frames() {
    said(&checks::t_protocol().await, "close the connection");
}

#[tokio::test(flavor = "multi_thread")]
async fn pipelined_replies_come_back_in_order() {
    said(&checks::t_pipeline().await, "answered in order");
}

#[tokio::test(flavor = "multi_thread")]
async fn the_server_matches_the_reference_model_on_every_type() {
    for (i, kind) in ["str", "list", "hash", "set", "zset", "keys"]
        .into_iter()
        .enumerate()
    {
        let (nonnull, errors) = checks::model_run(kind, 1000 + i as u64, 20_000).await;
        assert!(nonnull + errors <= 20_000, "{kind}");
        assert!(nonnull > 10_000, "{kind}: most replies carry a value");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn lazy_and_active_expiry_reclaim_keys() {
    said(&checks::t_expiry().await, "4000 live keys untouched");
}

#[tokio::test(flavor = "multi_thread")]
async fn scan_returns_every_stable_key_once() {
    said(&checks::t_scan().await, "returned exactly once");
}

#[tokio::test(flavor = "multi_thread")]
async fn fifty_clients_incr_without_losing_an_update() {
    said(&checks::t_concurrent_incr().await, "counter == 50000");
}

#[tokio::test(flavor = "multi_thread")]
async fn blocking_pops_are_fifo_and_time_out() {
    said(&checks::t_blocking().await, "served FIFO");
}

#[tokio::test(flavor = "multi_thread")]
async fn watch_aborts_a_conflicting_transaction() {
    said(&checks::t_transactions().await, "0 lost updates");
}

#[tokio::test(flavor = "multi_thread")]
async fn pub_sub_delivers_in_order_and_cuts_off_slow_readers() {
    said(&checks::t_pubsub().await, "slow subscriber cut off");
}

#[tokio::test(flavor = "multi_thread")]
async fn the_log_replays_rewrites_and_recovers_from_a_torn_tail() {
    let report = checks::t_aof().await;
    said(&report, "replay == original");
    said(&report, "recover exactly the committed prefix");
}

#[tokio::test(flavor = "multi_thread")]
async fn snapshots_round_trip_and_every_corruption_is_rejected() {
    said(&checks::t_rdb().await, "2000 corruptions all rejected");
}

#[test]
fn the_concurrency_model_benchmark_runs() {
    assert_eq!(checks::bench_models().len(), 4, "a header and three rows");
}

#[tokio::test(flavor = "multi_thread")]
async fn the_demo_session_and_throughput_table_run() {
    let report = checks::t_session_and_bench().await;
    said(&report, "PONG");
    said(&report, "(subscriber connection receives)");
    said(&report, "pipeline depth 100");
}
