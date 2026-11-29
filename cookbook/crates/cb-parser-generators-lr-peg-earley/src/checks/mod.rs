//! The checks. `cargo test` runs each one as a test (`tests/checks.rs`), and the demo binary runs them all in the
//! old order. Each prints its part of the report and panics with a message that names the grammar or string
//! when something is wrong.
//!
//! This file also holds the seeded xorshift RNG the random strings come from.

// In the order the demo binary runs them: LR, Earley, PEG, then the engines side by side.
mod agreement; // all engines vs the oracles on random strings, and the summary table
mod corpus; // the grammars, the oracles, random sentences
mod earley; // tree counting and the growth of Earley's work
mod lr; // FIRST/FOLLOW, tables, precedence, conflicts
mod peg; // packrat vs backtracking, left recursion, lookahead

pub use agreement::{Agreement, engines_agree, summary};
pub use earley::{earley_ambiguity, earley_work};
pub use lr::{conflicts, first_follow, lr_tables, precedence};
pub use peg::{peg_lookahead, peg_packrat};

/// A seeded xorshift RNG, so every run checks the same strings.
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
    pub(crate) fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
}
