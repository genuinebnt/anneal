//! The checks, one function per part of the report, in the order the binary prints them. `cargo test` runs each one
//! as a test (`tests/checks.rs`). Each returns the text it reports and panics with the old message when something is
//! wrong. Every random program comes from its own seed, so each check stands alone.

mod demos; // one small program per idea, where precision changes the answer
mod generate; // the seeded generator and random programs
mod soundness; // the concrete interpreter and the soundness and precision checks
mod tables; // precision over 1,500 programs, scaling, reorderable pairs

pub use demos::{demo_context, demo_field, demo_strong, demo_unify};
pub use tables::{precision_table, reorder_table, timing_table};
