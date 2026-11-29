//! RECIPE 306 (web): webhooks end to end: HMAC signatures, retries with backoff, replay protection, dead letters
//! LEVEL: advanced
//! Use in: webhooks (event delivery to customer endpoints, payment/Git-host style callbacks).   Run: cargo run --release -p cb-webhooks-signatures
//!
//! What: a SENDER that signs and delivers events, and a RECEIVER that must not trust the network.
//!  * Signature (Stripe style): header `Webhook-Signature: t=<unix ts>,v1=<hex HMAC-SHA256(secret, "<t>.<raw body>")>`.
//!    Signing the timestamp INTO the MAC is what makes the replay window enforceable.
//!  * Receiver: verify over the RAW BYTES (not parsed-and-reserialized JSON), compare without an early exit, reject
//!    a timestamp outside +/-300s (limits replay), DEDUPLICATE by event id (the sender is at-least-once), answer 2xx
//!    only after the event has been handed on, accept TWO active secrets so a secret can be ROTATED.
//!  * NOT FOR PRODUCTION: SHA-256 and HMAC are hand-written here. `ct_eq` has no early exit in the source, but the
//!    compiler gives no timing guarantee. Use your provider's library, or the `hmac` crate's `verify_slice`.
//!    The queue and the set of seen ids live in memory, so a crash loses both. A real receiver stores them durably
//!    BEFORE it answers 2xx.
//!  * Statuses: 408/425/429/5xx and transport errors => the sender retries, up to its attempt limit. Any other
//!    answer goes to the dead-letter list at once: a redirect, 409 (a known id with another body), and 400, also
//!    the 400 that a genuine delivery gets when the two clocks differ by more than the window.
//!  * Only the FIRST `Webhook-Signature` header is read.
//!  * Sender: exponential backoff with jitter, an injectable clock/sleeper (no real sleeping: virtual time), a max
//!    attempt budget and a DEAD-LETTER queue that can be re-driven. A fresh signature is made for every attempt.
//!  * Attacks shown being rejected: modified body, replayed old timestamp, wrong secret, missing/garbled header, and
//!    the classic bug of verifying a re-serialized JSON value.
//!
//! Retries can deliver an event twice, so the receiver must ignore repeats.
//! COMMON USES: payment providers (Stripe), Git hosts (GitHub X-Hub-Signature-256), chat/CRM/CI integrations,
//! your own platform's outbound event notifications.
//! Read: https://stripe.com/docs/webhooks , https://datatracker.ietf.org/doc/html/rfc9110 ,
//! https://developer.mozilla.org/en-US/docs/Web/HTTP/Headers/Retry-After

// Read the modules in the order a webhook travels: the hash and MAC, the signature header, the receiver that checks it,
// and the sender that retries. The loopback server and the transcript printer come last, and the checks after them.
mod crypto; // SHA-256, HMAC-SHA256, hex, and a compare with no early exit
mod receiver; // the axum receiver: verify the raw bytes, dedupe by id, hand on, answer
mod sender; // signing per attempt, backoff with jitter, a virtual clock, the dead-letter list
mod signature; // the `t=...,v1=...` header: sign it, parse it strictly, check MAC and time window
mod transcript; // a real loopback server and a `curl -v` style printer

pub mod checks;
