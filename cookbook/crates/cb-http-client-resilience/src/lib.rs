//! RECIPE 308 (web): a resilient HTTP client against a deliberately flaky server
//! LEVEL: advanced
//! Use in: HTTP clients (calling other services, downloading artifacts, surviving partial outages).   Run: cargo run --release -p cb-http-client-resilience
//!
//! What: a scripted FLAKY server (hand-written HTTP/1.1 over TCP so it can really drop connections, truncate bodies
//! and count accepted connections) and a reqwest-based client that survives it:
//!  * timeouts: a connect timeout and a per-attempt total timeout (a slow response is cut and retried).
//!  * RETRY POLICY: retry only IDEMPOTENT methods (GET/HEAD/PUT/DELETE/OPTIONS) or requests carrying an
//!    `Idempotency-Key`; a bare POST that fails after being sent is NOT retried (it may have been processed).
//!    Retry 5xx, 408, 429, transport errors; never 4xx. Exponential backoff with full jitter, and `Retry-After` is honoured.
//!    Delays use a recorded virtual clock (we assert them, then sleep only a few ms) so the recipe is fast and exact.
//!  * CIRCUIT BREAKER (closed -> open -> half-open -> closed) with an injectable clock: while open, calls fail fast
//!    WITHOUT touching the server (asserted by server-side counters).
//!  * CONCURRENCY LIMIT with a Semaphore (server-side in-flight gauge proves the cap).
//!  * HEDGING (tail-latency): if the first try is slow, fire a second one after a delay and take the first answer
//!    (only for idempotent requests, with a budget: it multiplies load).
//!  * CONNECTION POOLING: sequential requests reuse one TCP connection (server counts accepts); pooling disabled => N accepts.
//!  * STREAMING DOWNLOAD with RESUME: `Range: bytes=N-` + `If-Range`, then SHA-256 verification against a checksum header.
//!  * RESPONSE-SIZE LIMIT: reject by `Content-Length`, or abort mid-stream for chunked bodies.
//! COMMON USES: service-to-service calls, SDKs for third-party APIs, artifact/model/file downloaders, CI fetchers, anything
//! behind a load balancer that sometimes returns 502/503.
//! Read: https://datatracker.ietf.org/doc/html/rfc9110 , https://developer.mozilla.org/en-US/docs/Web/HTTP/Headers/Retry-After ,
//! https://developer.mozilla.org/en-US/docs/Web/HTTP/Guides/Range_requests , https://datatracker.ietf.org/doc/html/rfc7233
#![allow(clippy::doc_lazy_continuation)] // the header above is the page's text, kept as it was

// Read the modules bottom up: the hash and the transcript printer (plumbing), then the flaky server the client must
// survive, then the retry policy and the breaker around each call, then streaming downloads. The checks come last.
// Each module uses only the ones before it.
mod download; // a download that resumes with Range + If-Range and checks a SHA-256, and a body size limit
mod flaky; // a hand-written HTTP/1.1 server that fails on a script: 5xx, 429, slow, dropped, cut short
mod retry; // timeouts, retries with full jitter and Retry-After, idempotency, and a circuit breaker
mod sha256; // SHA-256 and hex, by hand, for the download's checksum
mod transcript; // a curl -v style printer, with the server's port shown as a name

pub mod checks;
