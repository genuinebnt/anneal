//! RECIPE 302 (web): cookies, server-side sessions, signed cookies and CSRF protection, by hand
//! LEVEL: advanced
//! Use in: login flows, web apps, any stateful HTTP service.   Run: cargo run --release -p cb-cookies-sessions-csrf
//!
//! WHAT: (1) `Set-Cookie` serialization and parsing (Path, Domain, Max-Age, Expires, Secure, HttpOnly,
//! SameSite) and a client-side cookie JAR that applies RFC 6265 domain/path/expiry/Secure/SameSite rules
//! (we assert which cookies go to which request). (2) Server-side SESSIONS: random 256-bit id from
//! /dev/urandom, store, ROTATION on login (session-fixation defence), idle and absolute timeouts driven by an
//! injectable clock. (3) SIGNED cookies: `value.base64url(HMAC-SHA256(secret, value))`, tamper detection with a
//! constant-time compare. (4) CSRF: signed double-submit token (cookie + `X-CSRF-Token` header, bound to the
//! session by HMAC) and what SameSite=Lax/Strict do. (5) A login -> authenticated call -> logout transcript
//! through reqwest (which has NO cookie feature here) with the jar handled manually.
//! WHY: cookies are ambient authority: the browser attaches them to every matching request, including ones a
//! hostile page triggers. Sessions and CSRF defences exist because of that single fact.
//! HOW: the session cookie is an opaque random id (state lives on the server, revocable); `HttpOnly` hides it
//! from scripts; no `Max-Age` makes it a browser-session cookie while the SERVER enforces idle/absolute limits;
//! `Secure` keeps it off plain HTTP (our jar refuses to send it over http://). SameSite: Strict = same-site
//! requests only; Lax (browser default) = also top-level cross-site GET navigations; None = always (needs
//! Secure). SameSite is defence in depth, the CSRF token is the primary control for state-changing requests.
//! Ids and tokens are redacted in the transcripts (`<TOKEN>`) because they are random.
//! COMMON USES: login/logout for server-rendered apps and SPAs with a same-site API; "remember me" vs session
//! cookies; signed preference/flash cookies without server storage; CSRF defence for cookie-authenticated
//! APIs; building HTTP clients/test harnesses that need cookie persistence (crawlers, API test suites).
//! Read: https://datatracker.ietf.org/doc/html/rfc6265 , https://developer.mozilla.org/en-US/docs/Web/HTTP/Cookies ,
//! https://developer.mozilla.org/en-US/docs/Web/HTTP

// Read the modules bottom up: the primitives (crypto, dates), one cookie and its attributes, the jar that decides which
// cookies a browser sends, signed values and sessions, and the app that puts them together. The transcript helpers
// and the checks come last. Each module uses only the ones before it.
mod app; // the web app: index, login, /me, /transfer, logout, /prefs
mod cookie; // Set-Cookie serialization and parsing, the Cookie header
mod crypto; // SHA-256, HMAC, constant-time compare, hex, base64url, OS random bytes
mod dates; // HTTP dates for Expires
mod jar; // the RFC 6265 cookie jar with SameSite
mod sessions; // signed values, CSRF tokens, sessions with rotation and timeouts
mod transcript; // a loopback server and curl -v style transcripts

pub mod checks;
