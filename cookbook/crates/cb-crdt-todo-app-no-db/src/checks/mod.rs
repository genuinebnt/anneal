//! The checks, one function per section of the report. `cargo test` runs each one as a test (`tests/checks.rs`), and
//! the binary runs them all in the old order and prints what they return. Each panics with a message that names the
//! list ordering and the seed when something is wrong.

mod demos; // small runs with fixed expectations
mod random; // 1000 scenarios per ordering, merge laws, interleaving
mod sim; // the lossy, reordering, partitioning network

pub use demos::{add_wins_vs_remove_wins, done_register_and_counter, gc_race, hlc, snapshot};
pub use random::{interleaving, strong_eventual_consistency};
