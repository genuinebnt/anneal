//! Every self-check of the lab, one test each. The checks live in `src/checks/`, because the binary runs them too
//! and prints what they return.

use rate_limiter_lab::checks;
use rate_limiter_lab::{
    FixedWindow, Gcra, INTERVAL_MS, LIMIT, LeakyMeter, SlidingCounter, SlidingLog, TokenBucket,
    WINDOW_MS,
};

#[test]
fn a_clock_that_goes_back_never_restores_quota() {
    checks::check_clock_rollback();
}

#[test]
fn a_burst_of_zero_admits_nothing() {
    checks::check_burst_zero();
}

#[test]
fn eviction_never_hands_quota_back_fixed_window() {
    checks::check_eviction(|| FixedWindow::new(LIMIT, WINDOW_MS));
}

#[test]
fn eviction_never_hands_quota_back_sliding_log() {
    checks::check_eviction(|| SlidingLog::new(LIMIT, WINDOW_MS));
}

#[test]
fn eviction_never_hands_quota_back_sliding_counter() {
    checks::check_eviction(|| SlidingCounter::new(LIMIT, WINDOW_MS));
}

#[test]
fn eviction_never_hands_quota_back_token_bucket() {
    checks::check_eviction(|| TokenBucket::new(LIMIT, INTERVAL_MS));
}

#[test]
fn eviction_never_hands_quota_back_leaky_meter() {
    checks::check_eviction(|| LeakyMeter::new(LIMIT, INTERVAL_MS));
}

#[test]
fn eviction_never_hands_quota_back_gcra() {
    checks::check_eviction(|| Gcra::new(LIMIT, INTERVAL_MS));
}

#[test]
fn per_key_state_has_the_sizes_the_table_prints() {
    checks::check_state_bytes();
}

#[test]
fn a_limit_lowered_during_admission_is_respected() {
    checks::check_limit_change_during_acquire();
}

#[test]
fn the_tables_show_each_algorithms_burst_behaviour() {
    let lines = checks::check_patterns();
    // three tables of a blank line, a title, a header and six rows
    assert_eq!(lines.len(), 3 * 9);
    assert!(lines[1].starts_with("== steady 2x overload"));
}

#[test]
fn the_token_bucket_allows_a_burst_then_the_steady_rate() {
    let lines = checks::check_token_bucket();
    assert!(lines[1].contains("admitted 10"));
}

#[test]
fn gcra_and_the_leaky_meter_decide_exactly_like_the_token_bucket() {
    checks::check_gcra_matches_token_bucket();
}

#[test]
fn per_key_limiting_protects_quiet_tenants() {
    let lines = checks::check_tenants();
    assert!(lines.last().unwrap().starts_with("per-key"));
}

#[test]
fn idle_keys_are_swept() {
    let lines = checks::check_idle_eviction();
    assert!(lines[1].ends_with("1000 keys tracked, 1 after 2 s idle sweep"));
}

#[test]
fn the_concurrency_limiter_caps_in_flight_requests_and_aimd_adapts() {
    let lines = checks::check_concurrency();
    assert!(lines[2].ends_with("leaked permits 0"));
}
