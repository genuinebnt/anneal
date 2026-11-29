//! The checks. `cargo test` runs each one as a test (`tests/checks.rs`), and the binary runs them all, in this order,
//! and prints the lines they return. Each panics with a message that names the operation when something is wrong.

mod swizzling; // invariants on tiny pools, and the comparison table
mod vmcache; // deterministic interleavings, and the multi-threaded stress
mod workload; // the oracle-checked workload Part A runs

pub use swizzling::{check_swizzling_comparison, check_swizzling_correctness};
pub use vmcache::{check_vmcache_interleavings, check_vmcache_stress};
