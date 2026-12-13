//! The checks. The binary runs them all, in order, on one seeded generator, and each prints its line of the report;
//! `cargo test` runs each one as a test (`tests/checks.rs`). Each panics with a clear message when something is wrong.
//! The ones that draw from the generator return the numbers they print, so a test can pin the binary's exact run.

mod codecs; // bit I/O, round trips through every codec, chunk policies
mod columns; // simple8b and the tag column
mod table; // bits per sample for each dataset and codec

pub use crate::corpus::Rng;
pub use codecs::{test_bit_io, test_policies, test_round_trips};
pub use columns::test_simple8b_and_tags;
pub use table::table;

/// The seed the demo binary starts from.
pub const SEED: u64 = 0x6071_1A5E_ED00_0860;
