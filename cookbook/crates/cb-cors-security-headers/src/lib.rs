//! RECIPE 304 (web): CORS from first principles, security headers, body limits, timeouts and Retry-After
//! LEVEL: intermediate
//! Use in: browser-facing APIs, hardening a service.   Run: cargo run --release -p cb-cors-security-headers
//!
//! WHAT: (1) SIMPLE vs PREFLIGHT cross-origin requests, a hand-written CORS middleware (origin allow-list,
//! credentials with a SPECIFIC origin never `*`, `Vary: Origin`, `Access-Control-Max-Age`) and tower-http's
//! `CorsLayer` configured identically, compared header by header on 10 scenarios against two real servers.
//! (2) A small model of what the BROWSER enforces (it reads the response and decides whether JS may see it)
//! versus what the server does (it executes the request regardless; curl/reqwest are never blocked).
//! (3) Security headers (HSTS, nosniff, CSP, Referrer-Policy, X-Frame-Options) via `SetResponseHeaderLayer`.
//! (4) Request body limits (413 via `RequestBodyLimitLayer`), request timeouts (408 vs 504 via `TimeoutLayer`),
//! and `Retry-After` on 429/503 with a client that honours both its delta-seconds and HTTP-date forms.
//! WHY: CORS is the most misunderstood browser feature: it is NOT access control. It relaxes the same-origin
//! policy for reading responses; a "simple" cross-origin POST still reaches your handler (so CSRF defences
//! are separate), and only non-simple requests are gated by an OPTIONS preflight the server answers.
//! HOW: a request is non-simple if its method is not GET/HEAD/POST, or it has a non-safelisted header
//! (`Authorization`, `X-Api-Key`, ...), or a Content-Type other than form/multipart/text-plain. The preflight
//! carries `Access-Control-Request-Method/Headers`; the answer lists what is allowed and for how long to cache
//! it. Responses that vary by Origin MUST send `Vary: Origin` or a shared cache serves one origin's headers
//! to another. `Access-Control-Allow-Credentials: true` needs an exact origin (tower-http panics on `*`).
//! COMMON USES: SPA front end on another origin calling an API; public read-only APIs (`*` without
//! credentials); locking APIs to known origins; defence-in-depth headers on every response; protecting against
//! oversized or slow requests; polite client back-off with `Retry-After` on rate limits and maintenance windows.
//! Read: https://developer.mozilla.org/en-US/docs/Web/HTTP/CORS , https://developer.mozilla.org/en-US/docs/Web/HTTP ,
//! https://datatracker.ietf.org/doc/html/rfc9110

// Read the modules in the order the header tells the story, after the transcript printer (plumbing): the API both
// CORS servers wrap, the hand-written CORS layer next to tower-http's, the browser's side of the rules, then the
// hardened server. The checks come last. Each module uses only the ones before it.
mod app; // the inner API, the origins, and a virtual clock
mod browser; // what the browser enforces: when it preflights, and when script may read the answer
mod cors; // CORS by hand as axum middleware, and tower-http's CorsLayer with the same settings
mod hardening; // security headers, a body limit, timeouts, and Retry-After with HTTP dates
mod transcript; // a loopback server with graceful shutdown, and a curl -v style printer

pub mod checks;
