//! The checks. `cargo test` runs each one as a test (`tests/checks.rs`), and the binary runs them all, in the order
//! of the old single file, printing their lines as they go. Each panics with a message when something is wrong.

mod hit_ratio; // LRU, CLOCK, LRU-2 and LRU-3 on a scan-polluted trace, and the real pool against the simulation
mod pool; // the scheduler's ordering and shutdown, the pool's semantics, and eight threads on one pool
mod replacer; // the replacer against a brute-force oracle

pub use hit_ratio::check_hit_ratio;
pub use pool::{check_concurrency, check_pool_semantics, check_scheduler};
pub use replacer::check_replacer;
/// The seeded xorshift generator for the random operations and the traces.
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() >> 11) as usize % n
    }
}
