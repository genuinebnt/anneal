//! The checks. `cargo test` runs each one as a test (`tests/checks.rs`), and the binary runs them all, in this order,
//! and prints the lines they return. Each panics with a message that names the history when something is wrong.

mod histories; // the scripted demo, the random histories, and the workload generator
mod perf; // the update-heavy table and the index-maintenance counts

pub use histories::{check_random_histories, check_scripted};
pub use perf::check_perf_table;

/// The seeded generator (xorshift64). Each check starts its own from a fixed seed; its field is private to `checks`
/// and its children, which build one with `Rng(seed)`.
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
}
