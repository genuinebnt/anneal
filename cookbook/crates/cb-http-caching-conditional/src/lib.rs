//! RECIPE 301 (web): HTTP caching and conditional requests: ETag, Last-Modified, Cache-Control, Vary, Range, If-Match
//! LEVEL: advanced
//! Use in: REST/CDN-facing APIs, download clients, optimistic concurrency.   Run: cargo run --release -p cb-http-caching-conditional
//!
//! WHAT: an axum server that implements the validators and preconditions of RFC 9110/9111 and a client that
//! exploits them. Strong `ETag` = quoted hash of the body; `If-None-Match` hit => `304 Not Modified` with no
//! body; `Last-Modified`/`If-Modified-Since` as the weaker date validator. A tiny client-side cache (injectable
//! clock) implements FRESHNESS (`max-age`) and REVALIDATION (`no-cache`, `must-revalidate`) and we assert the
//! exact number of network hits per scenario. `Vary` + `Accept`/`Accept-Encoding` negotiation (gzip via
//! tower-http), `Range` requests (206, 416, multi-range described), a resumable download that reconnects with
//! `Range: bytes=N-` + `If-Range` after the server kills the connection, and `If-Match` (412 on lost update).
//! WHY: the cheapest request is the one never sent, the second cheapest is a 304. Preconditions also give
//! optimistic concurrency without locks.
//! HOW: `no-cache` means "store it but ask before reuse"; `no-store` means "never keep it"; `immutable` says
//! a client need not revalidate while the response is fresh; `private` forbids shared caches (CDNs); `public` allows them. A response that
//! varies by a request header MUST say so in `Vary`, otherwise a shared cache serves the wrong variant.
//! Multi-range (`bytes=0-9,20-29`) would be answered as `multipart/byteranges`; servers may ignore it and send
//! 200 (we do), which is always legal. Dates are compared as parsed epoch seconds, never as strings.
//! COMMON USES: CDN/browser caching of APIs and assets (fingerprinted files with `immutable`), conditional
//! polling of feeds/config endpoints to save bandwidth, resumable large downloads (package managers, model
//! weights, video seeking), optimistic locking on PUT (`If-Match`), create-only PUT (`If-None-Match: *`).
//! Read: https://developer.mozilla.org/en-US/docs/Web/HTTP/Caching , https://datatracker.ietf.org/doc/html/rfc9111 ,
//! https://datatracker.ietf.org/doc/html/rfc9110 , https://developer.mozilla.org/en-US/docs/Web/HTTP

// Read the modules in the order a response is made and then reused: the hash behind the tags, the validators, the
// server that answers with them, and the client cache that keeps what it is sent. The loopback server and the
// transcript printer come last, and the checks after them.
mod cache; // a private client cache on an injectable clock: freshness, then revalidation
mod server; // the axum routes: /doc, /cc, /reval, /negotiate, /blob, /flaky, /notes
mod sha256; // SHA-256 and hex, by hand, only to make ETags
mod transcript; // a real loopback server and a `curl -v` style printer
mod validators; // strong ETags, HTTP dates, If-None-Match, If-Match, the 304 decision

pub mod checks;
