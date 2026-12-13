//! The checks: one function per vulnerable/fixed pair, in the order of the report. Each one (1) runs the attack against
//! the `vuln_*` function and asserts that it works, (2) runs the same attack against the fixed version and asserts
//! that it fails, and (3) checks that ordinary input still works. A check panics on the first assert that fails.
//! `cargo test` runs each one as a test (`tests/checks.rs`), and the binary runs them all and prints the report.

mod files; // 2, 3
mod injection; // 1, 4, 5, 14
mod limits; // 9, 10, 11
mod redos; // 8
mod requests; // 15, 16
mod secrets; // 12, 13
mod urls; // 6, 7

pub use files::{path_traversal, toctou};
pub use injection::{command_injection, log_injection, sql_injection, xss};
pub use limits::{input_limits, sizes_and_limits, stale_buffer};
pub use redos::redos;
pub use requests::{csrf, mass_assignment};
pub use secrets::{predictable_tokens, timing};
pub use urls::{open_redirect, ssrf};

/// Every pair, with the name the report prints.
pub const PAIRS: [(&str, fn()); 16] = [
    ("SQL injection", sql_injection),
    ("path traversal (5 broken variants)", path_traversal),
    ("TOCTOU on files", toctou),
    ("command and argument injection", command_injection),
    ("XSS output contexts", xss),
    ("SSRF and DNS rebinding", ssrf),
    ("open redirect", open_redirect),
    ("ReDoS", redos),
    ("integer overflow and truncation", sizes_and_limits),
    ("allocation, expansion and depth limits", input_limits),
    ("stale data in a reused buffer", stale_buffer),
    ("timing side channel", timing),
    ("predictable tokens", predictable_tokens),
    ("log injection", log_injection),
    ("mass assignment", mass_assignment),
    ("CSRF", csrf),
];
