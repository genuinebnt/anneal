//! The checks. `cargo test` runs each one as a test (`tests/checks.rs`), and the binary runs them all, in the order
//! of the old single file, with ONE seeded generator passed from check to check, so it prints the same numbers. Each
//! check prints its lines as it goes and panics with a message when something is wrong.

mod bitmaps; // WAH against plain position lists, random queries against a table scan, the compression table
mod hash; // both hash indexes against HashMap, and their growth statistics

pub use bitmaps::{check_compression, check_queries, check_wah};
pub use hash::{check_extendible, check_growth, check_linear};
