//! The checks, one function per section of the report. `cargo test` runs each one as a test (`tests/checks.rs`), and
//! the binary runs them all in the old order and prints what they return. Each panics with a message that names the
//! seed and the window kind when something is wrong.

mod assigners; // hand-written cases: assigners, a session merge with retractions, the idempotent commit
mod demos; // event time vs processing time, latency vs completeness, backpressure
mod generate; // seeded out-of-order logs and random scenarios
mod join; // the interval join against a nested loop
mod oracle; // batch GROUP BY and the trace oracle
mod random; // 1000 runs in bounds, 1000 beyond, and the mutation check

pub use assigners::assigners_and_session_retraction;
pub use demos::{backpressure, event_vs_processing_time, latency_completeness};
pub use join::interval_join;
pub use random::{in_bounds, mutations, out_of_bounds};
