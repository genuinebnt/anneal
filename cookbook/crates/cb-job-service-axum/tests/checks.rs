//! Every self-check of the capstone, one test each. The checks live in `src/scenarios.rs` and `src/checks.rs`, because
//! the binary runs them too. The scenarios share one service from start to end, so they are one test; each edge case
//! is its own test.

use job_service_axum::{checks, scenarios};

#[test]
fn the_scenarios_walk_the_whole_api() {
    scenarios::run_scenarios();
}

#[test]
fn a_cursor_at_u64_max_is_an_empty_page() {
    checks::edge_cursor_at_max();
}

#[test]
fn giving_up_on_shutdown_stops_no_job() {
    checks::edge_giving_up_on_shutdown();
}

#[test]
fn every_caller_of_shutdown_waits_and_retries_still_get_their_job() {
    checks::edge_every_shutdown_caller_waits();
}

#[test]
fn the_closed_flag_is_checked_under_the_store_lock() {
    checks::edge_closed_flag_under_lock();
}

#[test]
fn a_refused_change_leaves_the_clock_alone() {
    checks::edge_refused_change_keeps_clock();
}

#[test]
fn submits_racing_shutdown_are_all_counted() {
    checks::edge_submits_race_shutdown();
}

#[test]
fn a_job_cancelled_before_it_runs_never_starts() {
    checks::edge_cancel_before_run();
}

#[test]
fn an_accepted_cancel_wins_over_a_result() {
    checks::edge_cancel_wins_over_result();
}

#[test]
fn cancelled_is_reported_only_after_the_work_is_gone() {
    checks::edge_cancel_waits_for_work();
}

#[test]
fn unknown_routes_and_rejected_requests_use_the_error_shape() {
    checks::edge_error_shape();
}

#[test]
fn a_limit_of_zero_is_refused() {
    checks::edge_zero_limit_refused();
}

#[test]
fn sse_replays_and_ends() {
    checks::edge_sse_replays_and_ends();
}
