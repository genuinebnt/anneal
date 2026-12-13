//! The checks. The binary runs them all, in the order of the old single file, and prints what each found. `cargo test`
//! runs each one as a test (`tests/checks.rs`). A check panics with a clear message when something is wrong.

mod load; // M/M/c and Little's law, coordinated omission, the knee
mod quantiles; // the sketch's bound, the histogram's bucket, the edge cases
mod registry; // exposition round trips, the series cap, threads, the gauge that misses a burst

pub use load::{coordinated_omission_test, load_curve_test, queueing_test};
pub use quantiles::{edge_case_test, quantile_bounds_test};
pub use registry::{gauge_sampling_demo, registry_test};
