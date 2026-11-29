//! The lab: run every check, in the order of the old single file, and print the tables and lines they return.
//! A failed check panics, so the binary exits with an error.

use rate_limiter_lab::checks::*;
use rate_limiter_lab::{
    FixedWindow, Gcra, INTERVAL_MS, LIMIT, LeakyMeter, SlidingCounter, SlidingLog, TokenBucket,
    WINDOW_MS,
};

fn main() {
    check_clock_rollback();
    check_burst_zero();
    check_eviction(|| FixedWindow::new(LIMIT, WINDOW_MS));
    check_eviction(|| SlidingLog::new(LIMIT, WINDOW_MS));
    check_eviction(|| SlidingCounter::new(LIMIT, WINDOW_MS));
    check_eviction(|| TokenBucket::new(LIMIT, INTERVAL_MS));
    check_eviction(|| LeakyMeter::new(LIMIT, INTERVAL_MS));
    check_eviction(|| Gcra::new(LIMIT, INTERVAL_MS));
    check_state_bytes();
    check_limit_change_during_acquire();

    show(check_patterns());
    show(check_token_bucket());
    check_gcra_matches_token_bucket();
    show(check_tenants());
    show(check_idle_eviction());
    show(check_concurrency());
    println!("\nall assertions passed");
}

/// Prints a check's lines as soon as it returns, so a later failure still shows the tables before it.
fn show(lines: Vec<String>) {
    for line in lines {
        println!("{line}");
    }
}
