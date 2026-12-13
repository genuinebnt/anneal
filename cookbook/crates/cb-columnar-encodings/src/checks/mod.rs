//! The checks. The demo binary runs them all, in order, on one seeded generator; `cargo test` runs each one as a test
//! (`tests/checks.rs`). Each panics with a clear message when something is wrong. Timings are printed, never asserted.

mod dictionaries; // ordered vs unordered dictionaries, bytes per value by shape
mod random; // the seeded generator, column shapes, predicates
mod round_trips; // exact round trips, exact estimates, encoded scan == plain scan
mod speed; // row vs column layout, scan speed and zone maps

pub use dictionaries::{demo_dictionaries, size_table};
pub use random::Rng;
pub use round_trips::{bit_packing_edge_cases, test_round_trips, test_scans};
pub use speed::{demo_layout, demo_scan_speed};

/// The seed the demo binary starts from.
pub const SEED: u64 = 0x9E3779B97F4A7C15;
