//! The checks of the old single file. `cargo test` runs each one as a test (`tests/checks.rs`), and the binary runs
//! them all in order, printing their report lines as they go. Each panics with a message when a kernel leaves its
//! proven error bound.

mod batch; // the norm trick, batch layouts, early abandon, summation
mod float; // f32 kernels and Hamming kernels against their oracles
mod storage; // f16, bf16 and i8
mod support; // f64 oracles, test vectors, assert_close

pub use batch::{test_batch_and_early_abandon, test_norm_trick_cancellation, test_summation};
pub use float::{test_float_kernels, test_hamming};
pub use storage::test_half_and_int8;
