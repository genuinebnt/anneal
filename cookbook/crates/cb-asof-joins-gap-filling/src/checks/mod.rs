//! The checks. The demo binary runs them all, in order, on one seeded generator; `cargo test` runs each one as a test
//! (`tests/checks.rs`). Each check panics with a clear message when something is wrong, and prints what it found.

mod joins; // ASOF, window and interval joins against their oracles
mod policies; // order and duplicate policies, match rate against tolerance
mod random; // the seeded generator and random event streams
mod resample; // every fill rule against the oracle
mod time_zones; // civil dates, DST gaps and folds, local days

pub use joins::{test_asof, test_window_and_interval};
pub use policies::{test_policies, test_tolerance_table};
pub use random::Rng;
pub use resample::test_resample;
pub use time_zones::test_time_zones;

/// The seed the demo binary starts from.
pub const SEED: u64 = 0xA50F_6A95_0863;
