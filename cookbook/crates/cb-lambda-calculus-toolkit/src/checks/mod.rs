//! The checks, one function per part of the report, in the order the binary prints them. `cargo test` runs each one
//! as a test (`tests/checks.rs`). Each returns the text it reports and panics with a message that names the term when
//! something is wrong. The ones that draw random terms take the generator.

mod data; // Church and Scott encodings, fixed points under call-by-value
mod evaluation; // the strategy table, named vs de Bruijn, Church-Rosser, the machines
mod ski; // bracket abstraction and its round trip
mod syntax; // substitution, alpha, de Bruijn, the parser round trip

pub use crate::random::Rng;
pub use data::{cbv_and_fix, encodings};
pub use evaluation::{church_rosser, demo_strategies, machines, named_vs_db};
pub use ski::combinators;
pub use syntax::{alpha_and_db, demo_substitution, parse_print};

/// The seed the report uses. The binary draws every random term from one generator, in the report's order.
pub const SEED: u64 = 0x2545_F491_4F6C_DD1D;

/// The stack the checks need: substitution, reduction and the machine all recurse on deep terms.
pub const CHECK_STACK: usize = 256 << 20;

/// Runs `f` on a thread with a [`CHECK_STACK`]-sized stack. A panic inside `f` is raised again here, so a failed check
/// fails its test (and the binary, with exit code 101 as before).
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
