//! CAPSTONE 04 (rate-limiting): a deterministic laboratory comparing six rate-limit algorithms
//! LEVEL: capstone
//! Use in: API gateways, per-tenant quotas, choosing between limiter algorithms.   Run: cargo run --release -p cb-rate-limiter-lab
//!
//! WHAT: six algorithms behind one `Limiter` trait (fixed window, sliding log, sliding counter, token bucket,
//! leaky-bucket meter, GCRA), a per-key `KeyedLimiter` with idle eviction, and a lock-free concurrency limiter
//! with an AIMD (additive-increase / multiplicative-decrease) adaptive limit; its in-flight count and limit share one atomic
//! word, so admission checks the limit that is current at the moment it takes the slot.
//! WHY: every limiter trades accuracy, burst behaviour and memory differently. Seeing them run on identical
//! seeded traffic makes the trade-offs concrete instead of folklore.
//! HOW: time is never read from the OS. Each `check` takes `now_ms`, so a replay is exactly reproducible and the
//! whole lab runs in milliseconds. The harness measures the metric that matters to a protected backend: the
//! maximum number of ADMITTED requests in any 1-second sliding window.
//! CLOCKS: `now_ms` may go backwards. The five limiters that measure elapsed time keep the latest time they have seen and
//! treat an earlier one as that, so a rollback never refills or resets anything. GCRA compares the earlier time with its
//! stored schedule, which can only make it stricter, so it matches the token bucket only while time does not go back.
//!
//! COMMON USES: API gateway quotas (Stripe-style), login brute-force throttling, per-tenant fairness in multi-tenant
//! SaaS, outbound politeness toward third-party APIs, tower/governor middleware, database connection or in-flight
//! request caps, adaptive concurrency control (TCP-Vegas / Netflix-style) to shed load before collapse.
//! Read: https://stripe.com/blog/rate-limiters, https://github.com/boinkor-net/governor,
//! https://docs.rs/tower/latest/tower/limit/index.html

// Read the limiters first, then what wraps them. lib.rs holds the trait every limiter implements and the lab's
// settings; windows and buckets hold the six algorithms; keyed puts one limiter behind each key; concurrency limits
// requests in flight instead of requests per second. The lab's traffic, tables and claims are in checks/.
mod buckets; // token bucket, leaky-bucket meter, GCRA
pub mod checks;
mod concurrency; // requests in flight, with RAII permits and an AIMD limit
mod keyed; // one limiter per key, with idle eviction
mod windows; // fixed window, sliding log, sliding counter

pub use buckets::{Gcra, LeakyMeter, TokenBucket};
pub use concurrency::{ConcurrencyLimiter, Permit};
pub use keyed::KeyedLimiter;
pub use windows::{FixedWindow, SlidingCounter, SlidingLog};

pub const LIMIT: u32 = 10; // requests per window / burst size
pub const WINDOW_MS: u64 = 1000;
pub const INTERVAL_MS: u64 = WINDOW_MS / LIMIT as u64; // steady-state spacing: one request per 100 ms

/// Every algorithm answers one question: may a request arriving at `now_ms` proceed?
/// Time is an argument (not a global clock) so tests are deterministic. An earlier time than before must not restore quota.
pub trait Limiter {
    fn name(&self) -> &'static str;
    fn check(&mut self, now_ms: u64) -> bool;
    /// How long after its last check this limiter behaves exactly like a new one: the shortest safe idle eviction.
    fn recovery_ms(&self) -> u64;
    /// Bytes of the state that changes per key, counted the same way for every algorithm: field sizes without padding,
    /// plus heap for the log. Settings (limit, window, interval, tolerance) are left out because keys can share them; the
    /// structs in this lab store them in each instance anyway, so a `size_of` here would be larger.
    fn state_bytes(&self) -> usize;
}

/// The six algorithms, each set to [`LIMIT`] requests per [`WINDOW_MS`], in the order the tables list them.
pub fn lineup() -> Vec<Box<dyn Limiter>> {
    vec![
        Box::new(FixedWindow::new(LIMIT, WINDOW_MS)),
        Box::new(SlidingLog::new(LIMIT, WINDOW_MS)),
        Box::new(SlidingCounter::new(LIMIT, WINDOW_MS)),
        Box::new(TokenBucket::new(LIMIT, INTERVAL_MS)),
        Box::new(LeakyMeter::new(LIMIT, INTERVAL_MS)),
        Box::new(Gcra::new(LIMIT, INTERVAL_MS)),
    ]
}
