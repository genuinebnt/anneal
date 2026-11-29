//! RECIPE 307 (web): OAuth 2.0 authorization code flow with PKCE, three servers, full redirect chain
//! LEVEL: advanced
//! Use in: authentication (login with an identity provider, API access tokens).   Run: cargo run --release -p cb-oauth2-pkce-flow
//!
//! What: three real axum servers on loopback, named in the transcripts `app.test` (client app / BFF),
//! `as.test` (authorization server) and `rs.test` (resource server), plus a hand-driven "browser" that follows
//! redirects one hop at a time and prints each hop.
//!  * Authorization request: `response_type=code&client_id&redirect_uri&scope&state&code_challenge&code_challenge_method=S256`.
//!    The AS validates `client_id` and the EXACT `redirect_uri` BEFORE it ever redirects (never redirect to an unregistered URI).
//!  * Login + consent, then a 302 back to the app with `code` and `state`. The app checks `state` against its
//!    cookie-bound session (CSRF / login-CSRF defence).
//!  * Token endpoint: code is single use and short lived (60s virtual clock), `redirect_uri` must equal the one used
//!    at /authorize, and `code_verifier` must hash (SHA-256, base64url) to the stored `code_challenge`: so a stolen
//!    code alone is useless. Replaying a code revokes the tokens it produced.
//!  * Access token (10 min) + refresh token with ROTATION: every refresh returns a new refresh token; presenting an
//!    old one is treated as theft and revokes the whole token FAMILY.
//!  * Resource server validates tokens by introspection (RFC 7662; a JWT would be validated locally with a signature
//!    instead), enforces scopes: 401 + `WWW-Authenticate: Bearer`, 403 `insufficient_scope`.
//!  * Attacks asserted to fail: code interception without the verifier, state mismatch, code replay, redirect_uri
//!    tampering, expired code, PKCE downgrade.
//! Tokens are opaque and the PRNG is a fixed-seed xorshift only so that output is reproducible: use an OS CSPRNG in real code.
//! COMMON USES: "Sign in with ..." buttons, mobile/SPA apps (public clients: PKCE replaces the client secret),
//! API access delegation (GitHub/Google/Slack apps), BFF pattern where tokens never reach the browser.
//! Read: https://datatracker.ietf.org/doc/html/rfc6749 , https://datatracker.ietf.org/doc/html/rfc7636 ,
//! https://datatracker.ietf.org/doc/html/rfc6750 , https://datatracker.ietf.org/doc/html/rfc7662 ,
//! https://datatracker.ietf.org/doc/html/rfc9700
#![allow(clippy::doc_lazy_continuation)] // the header above is the page's text, kept as it was

// Read the modules in the order the servers depend on each other: the transcript helpers (the client app prints its
// back-channel calls with them), the crypto primitives and the protocol pieces all three servers share, then the
// authorization server, the resource server that asks it about tokens, and the client app that uses both. The checks
// come last, with the browser that drives the flows. Each module uses only the ones before it.
mod auth_server; // as.test: /authorize, consent, /token, /introspect
mod client_app; // app.test: a BFF that keeps the tokens server-side
mod crypto; // SHA-256, constant-time compare, base64url
mod protocol; // client id, lifetimes, PKCE challenge, percent-encoding, responses
mod resource_server; // rs.test: the notes API, introspection, scopes
mod transcript; // loopback servers and curl -v style transcripts

pub mod checks;

// The public API is the one piece that stands on its own: the S256 code challenge of a verifier.

pub use protocol::pkce_challenge;
