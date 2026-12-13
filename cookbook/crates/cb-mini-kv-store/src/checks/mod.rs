//! The checks. `cargo test` runs each one as a test (`tests/checks.rs`), and the binary runs them all, in the order
//! of the old single file. Each takes a folder of its own and panics, or returns an error, when something is wrong.

mod basics; // the demo, the merge on its own, a damaged table
mod model; // the model test against a BTreeMap, with crashes and torn records
mod regressions; // one check per bug an earlier version had
mod support; // a seeded generator, a temporary folder, a bloom audit

pub use basics::{check_corrupt_table, check_merge, demo};
pub use model::check_models;
pub use regressions::{
    check_bad_index_offsets, check_directory_syncs, check_failed_auto_flush, check_failed_delete,
    check_partial_append, check_reversed_scan, check_zero_filled_tail,
};
pub use support::TempDir;
