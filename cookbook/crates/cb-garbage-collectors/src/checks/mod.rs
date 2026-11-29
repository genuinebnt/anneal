//! The checks. `cargo test` runs each one as a test (`tests/checks.rs`), and the demo binary runs them all before it
//! prints its report. A failed check panics with a message that names the collector.

mod fuzz; // the differential fuzz and the barrier-off runs
mod mutator; // the seeded random mutator
mod oracle; // the model graph and the isomorphism check
mod scenarios; // one scripted scenario per collector

pub use fuzz::{FUZZ_OPS, FUZZ_SEEDS, barrier_off_runs, fuzz_collector};
pub use mutator::{Report, drive};
pub use scenarios::{
    demo_cheney, demo_generational, demo_incremental, demo_mark_sweep, demo_refcount,
};
