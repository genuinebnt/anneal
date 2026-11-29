//! The checks, in the order the demo runs them: the primitives against published vectors, then the account service
//! from the everyday core to the less known corners, then the production tips that can be asserted. Each check panics
//! on its first failed assert and prints a short report. `cargo test` runs them (`tests/checks.rs`), and the binary
//! runs them in order.

mod http; // the HTTP mapping: 401 for every failure, 423 with Retry-After, cookie flags
mod intermediate; // session fixation, remember-me theft, a hash upgrade, TOTP replay and recovery codes
mod lifecycle; // register, verify, log in, uniform errors, lockout, reset
mod vectors; // RFC test vectors, and the production tips

pub use http::less_known;
pub use intermediate::intermediate;
pub use lifecycle::everyday_core;
pub use vectors::{production_tips, vectors};
