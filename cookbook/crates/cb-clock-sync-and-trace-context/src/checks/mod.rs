//! The checks. The binary runs them all, in the order of the old single file, and prints what each found. `cargo test`
//! runs each one as a test (`tests/checks.rs`). A check panics with a clear message when something is wrong.

mod clocks; // Cristian and NTP, the clock filter, Berkeley, step against slew
mod critical_path; // a hand-built trace, then 600 simulated requests
mod trace_context; // the header table, the fuzz, the tracestate rules

pub use clocks::{demo_berkeley, demo_cristian_and_ntp, demo_step_vs_slew};
pub use critical_path::{demo_critical_path_hand_built, demo_simulation};
pub use trace_context::demo_traceparent_validation;
