//! The checks. `cargo test` runs each one as a test (`tests/checks.rs`), and the binary runs them all, in the order
//! of the old single file, before it prints its report. Each panics with a message that names the query or input
//! when something is wrong.

mod corpus; // seeded documents and queries
mod oracle; // the brute-force matcher the index is compared with
mod parts; // BM25 by hand, the codec, hostile input
mod search; // whole searches against the oracle, segments and merging, the demo

pub use corpus::{Rng, SEED, gen_docs};
pub use parts::{check_codec, check_hostile_input, hand_built_bm25};
pub use search::{
    check_final, check_phrases, check_queries, check_segments, check_substrings, demo,
};
