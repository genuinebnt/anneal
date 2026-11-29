//! RECIPE 303 (web): authentication on the wire: Basic, API keys, Bearer tokens and a from-scratch HS256 JWT
//! LEVEL: advanced
//! Use in: API security, auth middleware.   Run: cargo run --release -p cb-auth-basic-bearer-jwt
//!
//! WHAT: four schemes behind one axum server: HTTP Basic (parse `Authorization: Basic`, 401 +
//! `WWW-Authenticate` challenge), API keys (`X-API-Key`, stored hashed), opaque Bearer tokens (RFC 6750) and a
//! JWT (RFC 7519, HS256) implemented from scratch: base64url without padding, `header.payload.signature`,
//! HMAC-SHA256, `exp/nbf/iat/iss/aud/sub` validation with an injectable clock and leeway, `kid` key rotation,
//! all behind an axum `FromRequestParts` extractor. The classic attacks are mounted and REJECTED: `alg:none`,
//! algorithm confusion, tampered payload, expired / not-yet-valid tokens, wrong audience/issuer, unknown `kid`,
//! plus the timing leak of a naive signature compare versus a constant-time one.
//! WHY: authentication bugs are catastrophic and almost always come from trusting the token to describe how it
//! should be verified. Rules used here: the VERIFIER fixes the algorithm and the key set; the signature is
//! checked BEFORE any claim is believed; claims are checked against the server's expectations.
//! HOW: 401 = "I do not know who you are" (always with `WWW-Authenticate`); 403 = "I know you, you may not".
//! The access log records `auth=present|absent`, never the header value (asserted). Refresh flow: short-lived
//! access JWT + single-use rotating refresh token stored hashed; reusing a consumed refresh token signals theft
//! and revokes the whole token family. RS256 (asymmetric) needs big-integer RSA and is not implemented: with it,
//! pin the allowed `alg` per key so a public key can never be reused as an HMAC secret (shown in the confusion
//! demo with a deliberately vulnerable verifier).
//! COMMON USES: protecting REST APIs and microservices (service-to-service JWTs), mobile/SPA access+refresh
//! tokens, webhook/API-key partners, simple internal tools behind Basic over TLS, key rotation without downtime.
//! Read: https://datatracker.ietf.org/doc/html/rfc7519 , https://datatracker.ietf.org/doc/html/rfc6750 ,
//! https://datatracker.ietf.org/doc/html/rfc9110 , https://developer.mozilla.org/en-US/docs/Web/HTTP/Authentication

// Read the modules bottom up: the crypto primitives, the JWT codec and verifier, the service's state with the `Claims`
// extractor, and the routes for each scheme. The transcript helpers and the checks come last. Each module uses only
// the ones before it.
mod crypto; // SHA-256, HMAC, constant-time compare, hex, base64url and base64, OS random bytes
mod jwt; // HS256 encode, verify in the safe order, and a deliberately broken verifier
mod routes; // Basic, API key, opaque token, JWT routes, token and refresh, the access log
mod service; // users, hashed keys and tokens, the key ring, the Claims extractor
mod transcript; // a loopback server and curl -v style transcripts

pub mod checks;
