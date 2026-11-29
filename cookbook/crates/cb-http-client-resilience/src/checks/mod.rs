//! The checks: eleven sections against one flaky server ([`World`]), each printing its transcript. Each section panics
//! on its first failed assert. `cargo test` runs them (`tests/checks.rs`), each on a fresh server, and the binary runs
//! them in order on one.

mod breaker; // 6: closed, open, half-open, closed, counted on the server
mod load; // 7 and 8: a concurrency limit, and a hedged request
mod retries; // 1 to 5: backoff, Retry-After, timeouts, broken connections, and what must not be retried
mod transfers; // 9 to 11: connection pooling, a resumed download, and the response size limit

use std::sync::Arc;

use crate::flaky::{Flaky, start_flaky};

pub use breaker::breaker;
pub use load::load;
pub use retries::retries;
pub use transfers::transfers;

/// The flaky server's address and its state (scripts, counters).
pub struct World {
    base: String,
    st: Arc<Flaky>,
}

impl World {
    pub async fn start() -> World {
        let (base, st) = start_flaky().await;
        World { base, st }
    }
}
