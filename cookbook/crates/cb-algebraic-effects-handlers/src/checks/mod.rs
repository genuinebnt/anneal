//! The checks. `cargo test` runs each one as a test (`tests/checks.rs`), and the demo binary runs them all in the
//! old order. Each prints its part of the report and panics with a message that names the program when
//! something is wrong.
//!
//! This file also holds what they share: a seeded xorshift RNG and `run_all`, which runs a program on all three
//! implementations and insists they agree.

// In the order the demo binary runs them: the handler demos, the host demos, then the randomised checks.
mod agreement; // 500 random programs on all three implementations, and the state laws
mod handlers; // handlers written in the language: one perform, many meanings
mod host; // the host as the outermost handler: a resumable parser, Rust futures
mod random; // random programs

pub use agreement::{test_agreement, test_state_laws};
pub use handlers::{demo_composition_order, demo_effects, demo_one_shot, demo_scheduler};
pub use host::{demo_resumable_parser, demo_rust_async};

use crate::syntax::{T, show};
use crate::value::Obs;
use crate::{cps, free, machine};

/// A seeded xorshift RNG. The demo binary makes one and passes it from check to check, so every run checks the
/// same cases.
pub struct Rng(u64);
impl Rng {
    /// A generator that starts from `seed`.
    pub fn new(seed: u64) -> Rng {
        Rng(seed)
    }
    pub(crate) fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    pub(crate) fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
}

pub(crate) fn run_all(program: &T) -> Obs {
    let c = machine::run_with(program, false).0;
    let a = cps::run(program);
    assert_eq!(a, c, "CPS and stack machine differ on {}", show(program));
    let b = free::run(program);
    assert_eq!(
        b,
        c,
        "free monad and stack machine differ on {}",
        show(program)
    );
    c
}
