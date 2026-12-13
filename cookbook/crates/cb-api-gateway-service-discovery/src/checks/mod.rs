//! The checks. The binary runs them all, in the order of the old single file, and prints what each found. `cargo test`
//! runs each one as a test (`tests/checks.rs`). A check panics with a clear message when something is wrong.

mod discovery; // the registry's thresholds, P2C against random, rendezvous hashing
mod gateway; // four fault scenarios and their invariants
mod protect; // the breaker, the retry budget, hedging
mod routing; // the router against its oracle, deadline budgets

pub use discovery::{balancing_test, registry_test};
pub use gateway::gateway_test;
pub use protect::{breaker_exact, hedging_test, retry_budget_test};
pub use routing::{deadline_test, routing_test};
