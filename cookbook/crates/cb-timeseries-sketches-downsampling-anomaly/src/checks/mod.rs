//! The checks. `cargo test` runs each one as a test (`tests/checks.rs`), and the binary runs them all, in this order,
//! with ONE random number generator, and prints the lines they return. Each panics with the old message when a
//! technique misses its promise.

mod detectors; // anomaly detectors and change points
mod downsampling; // LTTB's greedy rule, lone spikes, the downsampling table
mod rng; // the seeded generator
mod sketches; // DDSketch and t-digest against exact quantiles
mod smoothing; // EWMA, decomposition-lite, the forecasting table

pub use detectors::{check_anomaly, check_changepoints};
pub use downsampling::{check_downsampling, check_lttb_properties};
pub use rng::Rng;
pub use sketches::{check_ddsketch, check_tdigest};
pub use smoothing::{check_decomposition, check_ewma, check_forecasting};

/// The seed the binary starts from. Every check draws from the same generator in turn, so the printed numbers depend
/// on the order the checks run in.
pub const SEED: u64 = 0x5E7C_41D5_0864;
