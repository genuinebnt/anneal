//! RECIPE 310 (web): form posts and file uploads: urlencoded + multipart/form-data parsed from scratch
//! LEVEL: intermediate
//! Use in: web apps (HTML forms, file upload endpoints, signed/untrusted input handling).   Run: cargo run --release -p cb-multipart-forms-uploads
//!
//! What: a real axum server with hand-written parsers, driven by a reqwest client that builds the multipart bytes
//! itself (reqwest's own `multipart` feature is not enabled in this crate, and neither is axum's `Multipart`, which needs
//! the `multer` crate: with `axum = { features = ["multipart"] }` the equivalent is
//! `while let Some(field) = multipart.next_field().await? { field.name(); field.file_name(); field.chunk().await? }`).
//!  * `application/x-www-form-urlencoded`: split on `&`/`=`, `+` => space, percent-decoding with strict validation (bad `%zz`,
//!    truncated `%`, invalid UTF-8 => 400), repeated keys kept in order; cross-checked against axum's own `Form` extractor.
//!  * `multipart/form-data` (RFC 7578 / RFC 2046): boundary from the Content-Type (quoted or not, <= 70 chars), a STREAMING
//!    state machine (preamble -> part headers -> data -> delimiter) that never holds more than one network chunk plus
//!    `len(delimiter)` bytes, even when a delimiter is split across chunks (asserted by feeding 1 byte at a time).
//!  * Per-part headers: Content-Disposition (`name`, `filename`, escaped quotes), Content-Type.
//!  * Uploads stream into a temp file with a SIZE LIMIT (413, partial file deleted); a 6 MB upload is accepted with a
//!    buffer of a few tens of KB (`max_buffered` is asserted and printed).
//!  * Security: filenames are untrusted (`../../etc/passwd` => 400, we store under a server-generated name); the
//!    Content-Type the client claims is NOT trusted: we sniff magic bytes and refuse mismatches (e.g. HTML sent as `image/png`).
//! COMMON USES: avatar/document/video uploads, CSV import, HTML form handling, API gateways that must bound memory, antivirus/scan queues.
//! Read: https://datatracker.ietf.org/doc/html/rfc7578 , https://developer.mozilla.org/en-US/docs/Web/HTTP ,
//! https://datatracker.ietf.org/doc/html/rfc9110
#![allow(clippy::doc_lazy_continuation)] // the header above is the page's text, kept as it was

// Read the modules in the order a request body meets them: urlencoded forms, then multipart (the boundary, the
// streaming parser, the part headers), the checks on untrusted names and types, and the server that streams uploads
// to disk. Then the client that builds multipart bytes by hand, and the loopback server and transcript printer.
mod client; // multipart bytes built by hand, and a printer that shows CR LF
mod multipart; // boundary, part headers, and the streaming state machine
mod safety; // untrusted filenames, magic-byte sniffing, the allowed types, FNV-1a
mod server; // the axum routes: two form parsers and the streaming upload handler
mod transcript; // a real loopback server and a `curl -v` style printer
mod urlencoded; // application/x-www-form-urlencoded: strict percent-decoding, repeated keys

pub mod checks;
