//! The checks, one function per part of the report, in the order the binary prints them. `cargo test` runs each one
//! as a test (`tests/checks.rs`). Each returns the text it reports and panics with the old message when something is
//! wrong.

mod differential; // NbE against the naive normaliser, and conversion against beta-eta normal forms
mod generate; // the seeded generator and random System T terms
mod naive; // the oracle: normalisation by substitution
mod programs; // the definitions and proofs, the wrong programs, holes

pub use differential::{test_conversion, test_nbe_vs_naive};
pub use generate::Rng;
pub use programs::{test_holes_and_scope, test_programs};

/// The seed the report uses. The two differential checks draw their random terms from one generator, in order.
pub const SEED: u64 = 0xD1B5_4A32_D192_ED03;

/// The stack the checks need: evaluation, read-back and the naive normaliser all recurse on deep terms.
pub const CHECK_STACK: usize = 128 << 20;

/// Runs `f` on a thread with a [`CHECK_STACK`]-sized stack. A panic inside `f` is raised again here, so a failed check
/// fails its test (and the binary). The hole store is per thread, so each call starts with no holes.
pub fn on_check_stack<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> T {
    let worker = std::thread::Builder::new()
        .stack_size(CHECK_STACK)
        .spawn(f)
        .unwrap();
    match worker.join() {
        Ok(v) => v,
        Err(panic) => std::panic::resume_unwind(panic),
    }
}
