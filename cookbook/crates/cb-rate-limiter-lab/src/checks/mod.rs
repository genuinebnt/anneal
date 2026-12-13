//! The checks. `cargo test` runs each one as a test (`tests/checks.rs`), and the binary runs them all, in this
//! order, and prints the lines they return. Each panics with a message that names the limiter when something is wrong.

mod edges; // a clock that goes back, burst 0, eviction, state sizes, a limit change during admission
mod lab; // the tables, GCRA against the token bucket, tenants, idle eviction, the concurrency limiter
mod traffic; // the seeded traffic and the replay harness

pub use edges::{
    check_burst_zero, check_clock_rollback, check_eviction, check_limit_change_during_acquire,
    check_state_bytes,
};
pub use lab::{
    check_concurrency, check_gcra_matches_token_bucket, check_idle_eviction, check_patterns,
    check_tenants, check_token_bucket,
};
