//! The checks. `cargo test` runs each one as a test (`tests/checks.rs`), and the demo binary runs them all in its
//! section 7. Each panics with a message that names the query or plan when something is wrong.

mod brute_force; // the oracle for the join order
mod differential; // (a) to (d): DP vs brute force, optimised vs naive, greedy vs DP
mod generate; // random queries and plan inspectors
mod regressions; // (h): each of these once failed

pub use differential::{
    Differential, GreedyVsDp, dp_matches_brute_force, greedy_never_beats_dp,
    optimised_matches_naive,
};
pub use regressions::regressions;

pub(crate) use generate::{actual_count, count_ops, hash_builds_smaller, uses_index};
