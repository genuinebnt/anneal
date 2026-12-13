//! RECIPE 910 (microservices): API gateway and service discovery: routing, TTL registry, load balancing, circuit breaker, bulkhead, retry budget, deadlines, hedging
//! LEVEL: advanced
//! Use in: the policy layer of a gateway, sidecar or RPC client: deciding WHERE a request goes and WHEN to stop sending it.   Run: cargo run --release -p cb-api-gateway-service-discovery
//! COMMON USES: Envoy (outlier detection, circuit breaking, retry budgets), Linkerd (P2C + latency, retry budgets), Consul/Eureka/etcd leases for registration, gRPC deadlines, hedged reads in large storage and search tiers.
//!
//! WHAT THIS IS: only the DECISIONS, on a VIRTUAL CLOCK (integer ms) with seeded latency and failure injection, so every threshold is
//! asserted exactly and every run is identical. For real sockets see `reverse_proxy_load_balancer` and `http_client_resilience`.
//! THE LAYERS, in the order a request meets them:
//!   1. ROUTE      : longest matching path prefix on SEGMENT boundaries (`/api/users` must not capture `/api/users-admin`).
//!   2. DEADLINE   : the client sends a remaining BUDGET in a header (`x-deadline-ms`); every hop subtracts the time it spent and forwards
//!                   the rest. A budget, not a wall-clock instant, so clocks need not agree. Nothing starts with an empty budget.
//!   3. DISCOVER   : instances register with a TTL lease and keep it alive by HEARTBEAT; active health checks eject and restore with
//!                   consecutive-result thresholds. A re-registration gets a new GENERATION, so a late message from the old process is ignored.
//!                   Both are needed: a heartbeat proves the process is alive, a probe proves it can serve.
//!   4. BALANCE    : round robin, least in-flight, POWER OF TWO CHOICES (pick 2 at random, take the less loaded), consistent hashing.
//!   5. PROTECT    : circuit BREAKER per instance (closed -> open -> half-open), BULKHEAD (cap in-flight per instance), RETRY BUDGET
//!                   (retries may add at most a fraction of the original traffic), HEDGING (for idempotent reads only).
//! BREAKER SUBTLETY: a call admitted while CLOSED may finish after the breaker opened and half-opened again. Every permit carries the
//! breaker's EPOCH; results from an older epoch are ignored, so a stale success cannot close a breaker.
//! RETRY ARITHMETIC: with 3 attempts at each of 3 layers a dead leaf receives 27x traffic. A budget bounds the multiplier at (1 + ratio)
//! per layer. P2C's point: random placement has maximum load ~ ln n / ln ln n above the mean; one extra sample makes it ~ ln ln n.
//! Read: https://sre.google/sre-book/handling-overload/ , https://sre.google/sre-book/addressing-cascading-failures/
//! Read: https://www.envoyproxy.io/docs/envoy/latest/intro/arch_overview/upstream/circuit_breaking
//! Read: Dean & Barroso, "The Tail at Scale" (CACM 2013, title only). Mitzenmacher, "The Power of Two Choices" (title only).
//!
//! TRY NEXT:
//!   - [S] Remove the epoch check in `Breaker::record`. Predict which assertion in `breaker_exact` fails, then run.
//!   - [S] Set the retry budget ratio to 100% in the outage run. Predict the attempts-per-request figure before running.
//!   - [M] Add slow-call detection: a success slower than a threshold counts as a failure. Show a brown-out that the error-only breaker misses.
//!   - [M] Make least-connections and P2C weighted (instances of different capacity) and extend the balls-into-bins test.
//!   - [A] PROJECT: put this policy layer in front of `axum` upstreams on loopback, with the registry in SQLite and the fencing store of `idempotency_dedup_leader_fencing_store` electing the health checker.
#![allow(clippy::doc_lazy_continuation, clippy::doc_overindented_list_items)] // the header above is the page's text, kept as it was

// Reading order: the layers in the order a request meets them (route and deadline, discovery and balancing,
// protection), then the simulation that puts them together. The checks come last.
pub mod checks;
mod discovery; // the TTL registry with probes and generations, and the balancers
mod gateway; // the whole gateway on a virtual clock with failure injection
mod protect; // the circuit breaker, the retry budget and hedging
mod routing; // the segment trie router and deadline propagation

pub use discovery::{Registry, consistent_pick};
pub use protect::RetryBudget;
pub use routing::{DEADLINE_HEADER, Headers, Route, RouteError, Router, forward_budget};

/// The seeded generator (SplitMix64). Paths, budgets, placements, latencies and arrivals all draw from it.
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        mix(self.0)
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
}

fn mix(mut z: u64) -> u64 {
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}
