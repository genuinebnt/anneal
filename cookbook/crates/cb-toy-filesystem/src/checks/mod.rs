//! The checks. `cargo test` runs each one as a test (`tests/checks.rs`), and the demo binary runs them all before it
//! prints its report. Each panics with a message that names the operation when something is wrong.

mod disk; // fsck on planted damage, garbage images, a real file
mod features; // hand-written checks, size limits, a full device
mod generate; // seeded random operations
mod model; // the reference model
mod random; // the model test and the crash test
mod regressions; // each of these once failed

pub use disk::{fsck_test, garbage_test, persistence_test};
pub use features::{enospc_test, feature_tests, limits_test};
pub use random::{CrashStats, ModelStats, Summary, crash_test, model_test, summary};
pub use regressions::regression_tests;

#[cfg(test)]
pub(crate) use generate::new_mem_fs;
