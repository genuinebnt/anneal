//! The checks, one function per line of the report, in the order the binary prints them. `cargo test` runs each one
//! as a test (`tests/checks.rs`). The ones that draw random terms take the generator, return the text they report,
//! and panic with a message that names the term or type when something is wrong.

mod differential; // part C: erased terms check at their core type
mod generate; // the seeded generator and type-directed generation
mod semantics; // progress and preservation, free theorems
mod subtyping; // width, depth, variance, both checkers agree, Liskov
mod suites; // accepted and rejected programs, the parser round trip

pub use differential::differential;
pub use generate::Rng;
pub use semantics::{free_theorems, preservation};
pub use subtyping::{liskov, subtyping};
pub use suites::{demo_and_suites, parse_roundtrip};

/// The seed the report uses. The binary draws every random term from one generator, in the report's order.
pub const SEED: u64 = 0x9E37_79B9_7F4A_7C15;

/// The stack the checks need: the checker, the evaluator and the generator all recurse on deep terms.
pub const CHECK_STACK: usize = 128 << 20;

/// Runs `f` on a thread with a [`CHECK_STACK`]-sized stack. A panic inside `f` is raised again here, so a failed check
/// fails its test (and the binary).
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
