//! The checks. `cargo test` runs each one as a test (`tests/checks.rs`), and the binary runs them all, in the order
//! of the old single file, printing each tree's report as it goes. Each panics with a message when an answer or a
//! bound is wrong.

mod concurrent; // eight threads on disjoint keys, then on overlapping hot keys with a linearizability check
mod sequential; // single-threaded: against a BTreeMap, with starved consolidators, with stalled splitters

pub use concurrent::{disjoint_concurrent, overlapping_linearizable};
pub use sequential::{
    sequential_differential, stalled_splitter_is_helped, starved_consolidators_stay_bounded,
};

/// Threads in each concurrent check.
pub const THREADS: usize = 8;
/// Operations each thread runs.
pub const OPS_PER_THREAD: usize = 25_000;
/// The seeded xorshift generator each test and each thread uses.
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
}
