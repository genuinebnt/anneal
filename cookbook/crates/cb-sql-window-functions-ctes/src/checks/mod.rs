//! The checks. `cargo test` runs each one as a test (`tests/checks.rs`), and the binary runs them all, in this order,
//! and prints the lines they return. Each panics with a message that shows the input when something is wrong.

mod cte; // materialised vs inlined, recursive CTEs against three oracles
mod grouping; // one pass vs per-set rescans, and the ROLLUP demo
mod lateral; // LATERAL top-2 and decorrelation
mod tables; // random tables, specs and the function list
mod window; // the demo, 500 random tables, the timing

pub use cte::{check_cte, check_recursive_cte};
pub use grouping::{check_grouping_demo, check_grouping_random};
pub use lateral::check_lateral;
pub use window::{check_window_demo, check_window_random, check_window_speed};

/// The seeded generator (xorshift64). Each check starts its own from a fixed seed. The field is private to `checks`
/// and its children, which build one with `Rng(seed)`.
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n.max(1)
    }
}
