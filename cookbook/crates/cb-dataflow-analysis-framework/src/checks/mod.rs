//! The checks, one function per part of the report, in the order the binary prints them. `cargo test` runs each one
//! as a test (`tests/checks.rs`). Each returns the text it reports and panics with the old message when something is
//! wrong.

mod battery; // random CFGs: monotone, fixpoint, order-independent, sound; failure injection; ladders
mod demo; // the hand-written CFG through all six analyses
mod generate; // random CFGs and ladder CFGs
mod soundness; // the concrete interpreter and the soundness check of each analysis

pub use crate::framework::Rng;
pub use battery::{battery, ladders};
pub use demo::demo;

/// The seed the report uses. The battery draws every random CFG, input and fact from one generator, in order.
pub const SEED: u64 = 0x00DA_7AF1_0D00_0001;
