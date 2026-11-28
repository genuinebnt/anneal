//! The checks: the six sections the demo prints, from the building blocks to concurrent HTTP clients. `cargo test`
//! runs each section as a test (`tests/checks.rs`), and the binary runs them in order. Each section writes its report
//! to `out` as it goes (the binary passes stdout) and panics on the first failed check.

/// Writes one line to `out`, like `println!` does to stdout.
macro_rules! say {
    ($out:expr, $($arg:tt)*) => {
        writeln!($out, $($arg)*).unwrap()
    };
}

mod blocks; // 1: folding, edit distance, LRU, histogram, regressions
mod concurrency; // 6: 8 clients against 300 writes, replayed against the oracle
mod generate; // seeded terms and queries, the curated dictionary, the check printer
mod oracle; // 2 and 3: engine == oracle, cold and cached; cache invalidation
mod service; // 5: the HTTP transcript
mod stores; // 4: RwLock against snapshot swap under load

pub use blocks::building_blocks;
pub use concurrency::concurrency;
pub use oracle::{Corpus, cache_invalidation, oracle_equality};
pub use service::http_transcript;
pub use stores::choose_store;
