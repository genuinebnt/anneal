//! Every check of the server, one test each. The checks live in `src/checks/`, because the demo binary runs them too
//! and prints each `[ok]` line. They are the same checks in the same words.
//!
//! The binary runs them one after another, and so do these tests: each takes one lock first. Several checks wait on
//! timeouts of a few hundred milliseconds, and the load test would crowd them if it ran at the same time.

use std::sync::{Mutex, MutexGuard, Once};

use mini_http_server_thread_pool::checks::{self, Fixture};

static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());

fn turn() -> MutexGuard<'static, ()> {
    static QUIET: Once = Once::new();
    QUIET.call_once(checks::quiet_handler_panics);
    // a failed check poisons the lock; the next test may still run
    ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner())
}

#[test]
fn building_blocks_histogram_parser_and_writer() {
    let _turn = turn();
    checks::building_blocks();
}

#[test]
fn one_server_routes_pipelines_bodies_errors_files_streams_and_metrics() {
    let _turn = turn();
    checks::main_server(&Fixture::new());
}

#[test]
fn keep_alive_limits_and_timeouts() {
    let _turn = turn();
    checks::keep_alive(&Fixture::new());
}

#[test]
fn a_saturated_pool_sheds_load_with_503() {
    let _turn = turn();
    checks::saturation(&Fixture::new());
}

#[test]
fn a_panicking_handler_costs_no_worker() {
    let _turn = turn();
    checks::handler_panic(&Fixture::new());
}

#[test]
fn graceful_shutdown_finishes_in_flight_work() {
    let _turn = turn();
    checks::graceful_shutdown(&Fixture::new());
}

#[test]
fn three_servers_serve_the_load_test_correctly() {
    let _turn = turn();
    checks::load_comparison(&Fixture::new());
}
