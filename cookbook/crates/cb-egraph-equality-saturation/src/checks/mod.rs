//! The checks. `cargo test` runs each one as a test (`tests/checks.rs`), and the demo binary runs them all and
//! prints what each returns. Each panics with a message that names the term when something is wrong.
//!
//! This file also holds what they share: a seeded xorshift RNG and a generator of random terms.

// In the order the demo binary runs them: soundness (checks 1 and 2), extraction (3), saturation (4 and 5), and the
// demos, which run between checks 4 and 5.
mod demos; // the four demos
mod extraction; // 3: tree DP vs a layered oracle, greedy DAG vs exhaustive
mod saturation; // 4 and 5: rule-order independence, meaning kept on 2000 random terms
mod soundness; // 1 and 2: rules agree with the evaluator, rebuild agrees with brute-force closure

pub use demos::{demo_arithmetic, demo_explosion, demo_horner, demo_tensor_like};
pub use extraction::{test_dag_extraction, test_extraction_oracle};
pub use saturation::{test_order_independence, test_semantics};
pub use soundness::{test_congruence, test_rules_sound};

use crate::lang::{Op, Term};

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
    pub(crate) fn chance(&mut self, pct: u64) -> bool {
        self.below(100) < pct
    }
    pub(crate) fn small(&mut self) -> i64 {
        // mix of tiny values (to hit identities) and wide values (to exercise wrapping)
        if self.chance(70) {
            self.below(11) as i64 - 5
        } else {
            self.next() as i64
        }
    }
}

pub(crate) fn gen_term(rng: &mut Rng, depth: u32) -> Term {
    if depth == 0 || rng.chance(25) {
        return if rng.chance(55) {
            Term::leaf(Op::Var(rng.below(3) as u8))
        } else {
            Term::leaf(Op::Num([0, 1, 2, 3, -1][rng.below(5) as usize]))
        };
    }
    match rng.below(10) {
        0..=3 => Term::node(Op::Add, gen_term(rng, depth - 1), gen_term(rng, depth - 1)),
        4..=6 => Term::node(Op::Mul, gen_term(rng, depth - 1), gen_term(rng, depth - 1)),
        7..=8 => Term::node(Op::Sub, gen_term(rng, depth - 1), gen_term(rng, depth - 1)),
        _ => Term::node(
            Op::Shl,
            gen_term(rng, depth - 1),
            Term::leaf(Op::Num(rng.below(4) as i64)),
        ),
    }
}
