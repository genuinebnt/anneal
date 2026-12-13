//! The checks: the two parts of the old file. The binary and the tests both run them, and a failed check panics with
//! the old message.

mod corpus; // the synthetic hybrid corpus
mod filtered; // part 1: filtered ANN and the planner
mod hybrid; // part 2: BM25, RRF and weighted fusion

pub use filtered::part_filtered;
pub use hybrid::part_hybrid;
