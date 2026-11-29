//! The checks. The demo binary runs them all and prints what they find; `cargo test` runs each one as a test
//! (`tests/checks.rs`). Each panics with a clear message when something is wrong.

mod demos; // one page, updates and overflow, checksums
mod model; // 30000 random ops against a HashMap, and two backends that must agree
mod random; // the seeded generator, record sizes, the digest
mod workloads; // placement strategies and space utilisation

pub use demos::{corruption_demos, page_demo, update_demo};
pub use model::{backends_agree, model_check};
pub use workloads::{placement_demo, workload_table};
