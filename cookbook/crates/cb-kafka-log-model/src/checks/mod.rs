//! The checks. The binary runs them all, in the order of the old single file, and prints what they found. `cargo test`
//! runs each one as a test (`tests/checks.rs`). A check panics with a clear message when something is wrong.

mod delivery; // seeded schedules for each delivery mode, and the topic invariants
mod demos; // partitioning, idempotence, rebalancing
mod model; // the partition log, compaction and replication on 200 seeds

pub use delivery::check_delivery_modes;
pub use demos::{demo_idempotence, demo_partitioning, demo_rebalance};
pub use model::check_log_models;
