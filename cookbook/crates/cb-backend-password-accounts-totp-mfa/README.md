# cb-backend-password-accounts-totp-mfa

The life of an account, from signup to a second factor. Passwords are hashed with PBKDF2, and every primitive is
written by hand so you can see it: SHA-1, SHA-256, HMAC, PBKDF2, HOTP, TOTP and base32, each checked against its
RFC's test vectors. On top sits an account service on SQLite. It verifies emails, locks an account after repeated
failures, resets passwords, rotates sessions and remember-me cookies, and adds TOTP with recovery codes. The
lifecycle logic is the real lesson; the hand-written crypto is only there to be read.

This was once a single 1,000-line example file. It is now a crate with one module for each part, so you can read one
part at a time. The behaviour and the checks are the same as before. `src/lib.rs` keeps the original header, with its
cheat sheet and what to use in production instead.

## Run it

From the `cookbook/` folder:

```sh
cargo run --release -p cb-backend-password-accounts-totp-mfa   # every section, with a short report each
cargo test --release -p cb-backend-password-accounts-totp-mfa  # the same sections as tests, plus unit tests
```

The database is in memory, the clock is a number the checks move by hand, and the random source is seeded, so every
run is the same. Only the timing of 100k PBKDF2 iterations changes; it is printed, never asserted.

## Reading order

Read the modules from the bottom up. Each file uses only the files above it.

| File | Part |
|---|---|
| `src/crypto.rs` | The primitives by hand: SHA-256, SHA-1, HMAC, PBKDF2, a constant-time compare, hex, base32, HOTP, TOTP. |
| `src/service.rs` | The store and its tools: the tables, the clock, password hashing and policy, one-time tokens. |
| `src/mfa.rs` | Enrol TOTP, check a code or a recovery code, and refuse a replayed code. |
| `src/lifecycle.rs` | Register, verify, log in (with the second factor) and lockout, sessions, remember-me, reset. |

The checks have their own folder.

| File | What it holds |
|---|---|
| `src/checks/vectors.rs` | The published RFC values, and the production tips that can be asserted. |
| `src/checks/lifecycle.rs` | The everyday core: uniform errors, lockout and reset. |
| `src/checks/intermediate.rs` | Session fixation, remember-me theft, a hash upgrade, TOTP replay and recovery codes. |
| `src/checks/http.rs` | The HTTP mapping through an axum router called in process: 401 for every failure, 423 when locked. |
| `tests/checks.rs` | The sections as tests, one each. |
| `src/main.rs` | The demo binary. |

Unit tests sit at the bottom of the module they test.

## Why the checks live in the library

The page tells readers to `cargo run` the crate and read its report. So the binary has to run the checks, and the
tests have to run the same ones. Both can only reach the library, so `src/checks/` lives there. Each section builds
its own service on its own in-memory database, so the tests run side by side.

`./study.sh backend_password_accounts_totp_mfa --blank` empties the bodies in the four parts and keeps the checks.

## What is public

Only `checks`, for the binary and the tests. The service is `pub(crate)`: never ship hand-rolled crypto. The header
names the crates to use instead. `Session::expires` is never read here (the HTTP check sends the same TTL as the
cookie's `Max-Age`), so it carries an `#[expect(dead_code)]` with that reason.

## Dependencies

rusqlite (bundled SQLite) is the store, parking_lot guards it, axum and tower (`oneshot`) run the HTTP check without
a socket, serde_json reads the login body, and tokio runs the async check. The versions match the cookbook workspace.

## What changed in the split

The HTTP check compared each failed login's status with an `if` whose two branches were both 401. It now asserts 401
directly, as clippy asks, and a comment says why. The prime sieve uses `is_multiple_of`. Nothing that runs changed.
