//! RECIPE 311 (web): a reverse proxy / load balancer in front of three backends (axum + reqwest)
//! LEVEL: advanced
//! Use in: gateways (edge proxy, API gateway, sidecar).   Run: cargo run --release -p cb-reverse-proxy-load-balancer
//!
//! What: a real proxy (`proxy.test`) forwarding to three real backends (`b1.test`, `b2.test`, `b3.test`), with transcripts of BOTH legs.
//!  * Forwarding: method, path, query, headers and body (large bodies are STREAMED, small ones are buffered so they can be retried).
//!  * HOP-BY-HOP headers (Connection and every header it names, Keep-Alive, TE, Trailer, Transfer-Encoding, Upgrade, Proxy-*)
//!    are meaningful for one TCP hop only and are stripped in both directions.
//!  * `X-Forwarded-For/Proto/Host` and `Forwarded` (RFC 7239). A client can SEND these headers, so an edge proxy must overwrite
//!    them (or only extend them when the peer is a trusted proxy) and a backend must read the chain from the RIGHT, skipping trusted hops:
//!    taking the leftmost value lets anyone spoof their IP (rate limits, allow-lists, audit logs).
//!  * Balancing strategies behind a `Strategy` trait: round robin, least connections, smooth weighted round robin (nginx style), and
//!    consistent hashing with virtual nodes (sticky sessions; when a backend dies only ITS keys move). Exact distributions are asserted.
//!  * Health: active checks (probe `/healthz`, thresholds in both directions), passive ejection (consecutive failures, injectable clock,
//!    timed recovery), retries on another backend for idempotent requests (and for connect errors, where nothing was sent), timeouts
//!    mapped to 504, unreachable upstream to 502, no healthy upstream to 503 + Retry-After.
//!  * `X-Request-Id`: accepted if well-formed, otherwise generated; propagated to the backend and echoed to the client.
//! COMMON USES: nginx/HAProxy/Envoy-style edge proxies, API gateways, canary routing, per-tenant sticky routing, service-mesh sidecars.
//! Read: https://datatracker.ietf.org/doc/html/rfc7239 , https://datatracker.ietf.org/doc/html/rfc9110 ,
//! https://developer.mozilla.org/en-US/docs/Web/HTTP/Headers/Forwarded , https://datatracker.ietf.org/doc/html/rfc7230
#![allow(clippy::doc_lazy_continuation)] // the header above is the page's text, kept as it was

// Read the modules in the order a request meets them: the backends it ends up at, the strategies that choose one, the
// proxy's view of its upstreams (counters, health), and the proxy handler itself. The transcript helpers come first,
// because the backends are named servers; the checks come last. Each module uses only the ones before it.
mod backends; // b1 to b3: echo what they received, with test controls
mod proxy; // the handler: headers, bodies, retries, error mapping
mod strategy; // round robin, least connections, smooth weighted, consistent hash
mod transcript; // named loopback servers and curl -v style transcripts
mod upstream; // per-backend state, forwarding mode, hop-by-hop list, health

pub mod checks;

// The public API is the part that stands on its own: the rule a backend uses to find the real client address.

pub use upstream::real_client_ip;
