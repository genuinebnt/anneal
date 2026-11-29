//! RECIPE 915 (web): security pitfalls as testable vulnerable/fixed pairs: injection, traversal, SSRF, XSS, ReDoS, timing, randomness, limits, CSRF
//! LEVEL: intermediate
//! Use in: reviewing request handlers, writing security regression tests, learning why the obvious fix is not enough.   Run: cargo run --release -p cb-security-pitfalls-secure-coding
//! COMMON USES: any service that takes input from outside: web handlers, file servers, webhooks that fetch URLs, protocol parsers, admin tools.
//!
//! DEFENSIVE TEST FIXTURES. Every attack string here exists so a test can show that the FIXED function resists it. Everything runs
//! in-process or in a private temporary directory: no network, and the only "payload" any command runs is `echo`. The `vuln_*`
//! functions are deliberately broken: never copy them.
//! THE SHAPE OF EACH PAIR: (1) the attack SUCCEEDS against `vuln_*` (so the test really exercises the bug), (2) the same attack
//! FAILS against the fixed version, (3) ordinary input still works (a fix that rejects everything proves nothing).
//! THE COMMON ROOT: data crossing into a place where it is interpreted as CODE or STRUCTURE (SQL, shell, path, HTML, URL, log
//! line, object fields). The fix is to keep data and structure separate (parameters, argument vectors, typed DTOs), or where that
//! is impossible, to PARSE strictly, then check the parsed value, then use THAT value (not the original string).
//! WHAT RUST DOES AND DOES NOT DO: safe Rust prevents out-of-bounds reads, use-after-free and data races. It does NOT prevent
//! injection, traversal, logic errors, secrets left in a reused buffer, arithmetic wrapping in release builds (unless
//! `overflow-checks` is on), unbounded recursion (a stack overflow aborts the process) or unbounded allocation.
//! LIMITS: these are focused demonstrations, not a security library. In production use maintained crates (`url`, `ammonia` or a
//! templating engine with auto-escaping, `regex`, `subtle`, `getrandom`) and get a review. The timing demo counts comparisons
//! instead of measuring time; constant-time guarantees against an optimising compiler need `subtle` or assembly-level checks.
//! Unix only for the symlink, TOCTOU, shell and /dev/urandom parts.
//! Read: https://cheatsheetseries.owasp.org/ and https://owasp.org/www-community/attacks/Path_Traversal
//! Read: https://doc.rust-lang.org/std/process/struct.Command.html and https://swtch.com/~rsc/regexp/regexp1.html
//!
//! TRY NEXT:
//!   - [S] In `fixed_resolve` remove the second (canonicalised) check and predict which attack gets through.
//!   - [S] Add `100.64.0.0/10` (carrier-grade NAT) to an attack list and check whether `is_public` blocks it; read the code to see why.
//!   - [M] Add a CSS-context encoder and say why "escape it" is not an acceptable answer for a CSS `url()`.
//!   - [M] Make `fixed_open_no_follow` safe against a symlinked PARENT directory (hint: openat one component at a time).
//!   - [A] PROJECT: wrap three of these as `axum` extractors (`SafePath`, `SafeRedirect`, `CsrfGuarded`) so a handler cannot receive an unchecked value.

// Read the pitfalls in the order of the report: the injections, the file system, URLs, regular expressions, sizes and
// limits, secrets, then requests that lie about who sent them. Each module holds the `vuln_*` functions and their
// fixed versions. The attacks live in `checks/`, one file per module.
mod files; // 2, 3: path traversal and TOCTOU
mod injection; // 1, 4, 5, 14: SQL, shell and arguments, HTML/JS/URL contexts, log lines
mod limits; // 9, 10, 11: integer sizes, input-driven allocation and depth, a reused buffer
mod redos; // 8: a backtracking matcher and a Thompson NFA for the same patterns
mod requests; // 15, 16: mass assignment and CSRF
mod rng; // the seeded generator the checks and one bad token generator use
mod secrets; // 12, 13: comparing secrets, and tokens that can be predicted
mod tempdir; // the private scratch folder the checks work in
mod urls; // 6, 7: SSRF with DNS rebinding, and open redirects

pub mod checks;
