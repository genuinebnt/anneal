//! The checks. `cargo test` runs each one as a test (`tests/checks.rs`), and the demo binary runs them all in the
//! report's order. Each returns the line(s) it reports, and panics with a message that names the case when something
//! is wrong.

mod der; // layer (a)
mod fuzz; // the decoder and parser never panic
mod tls; // layer (c)
mod x509; // layer (b)

pub use der::der_round_trips;
pub use fuzz::fuzz;
pub use tls::{handshakes, key_schedule};
pub use x509::{bit_flips, certificates, chain_validation, time_and_names};
