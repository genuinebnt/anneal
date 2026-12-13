//! The checks. `cargo test` runs each one as a test (`tests/checks.rs`), and the demo binary runs them all and
//! prints what each returns. Each panics with a message that names the program when something is wrong.
//!
//! This file also holds what they share: a seeded xorshift RNG, and `replay`, which runs every counterexample
//! on the concrete interpreter.

use std::collections::BTreeMap;

use crate::concrete::{Res, run_concrete};
use crate::lang::Program;

// In the order the demo binary runs them: (a) the solver, (b, c, e) the suite, (d) random programs, then the demos.
mod demos; // path explosion, the concolic needle, the loop bound
mod random; // (d): 400 random programs
mod solver; // (a): the solver against brute force
mod suite; // (b), (c), (e): 12 buggy and 6 safe programs

pub use demos::{demo_concolic_needle, demo_loop_bound, demo_path_explosion};
pub use random::test_random_programs;
pub use solver::test_solver_vs_brute_force;
pub use suite::test_suite;

/// A seeded xorshift RNG, so every run checks the same cases.
pub(crate) struct Rng(u64);
impl Rng {
    pub(crate) fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }
    pub(crate) fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
    pub(crate) fn range(&mut self, lo: i64, hi: i64) -> i64 {
        lo + self.below((hi - lo + 1) as u64) as i64
    }
    pub(crate) fn chance(&mut self, pct: u64) -> bool {
        self.below(100) < pct
    }
}

pub(crate) fn replay(p: &Program, bugs: &BTreeMap<usize, Vec<i64>>) {
    for (id, input) in bugs {
        assert!(
            input
                .iter()
                .zip(&p.bounds)
                .all(|(x, b)| b.0 <= *x && *x <= b.1),
            "{}: counterexample outside bounds",
            p.name
        );
        assert_eq!(
            run_concrete(p, input),
            Res::Fail(*id),
            "{}: counterexample {input:?} does not fail assert {id} when replayed",
            p.name
        );
    }
}
