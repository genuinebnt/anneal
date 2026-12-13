//! RECIPE 1202 (web-backend): account lifecycle: password hashing (PBKDF2 from scratch), email verify, reset, lockout, sessions, TOTP + recovery codes.
//! LEVEL: advanced
//! Use in: any app with its own accounts (login, signup, password reset, 2FA)   Run: cargo run --release -p cb-backend-password-accounts-totp-mfa
//! COMMON USES: SaaS signup/login, admin consoles with 2FA, "forgot password" flows, remember-me cookies, authenticator-app MFA.

//!
//! Extends: auth_basic_bearer_jwt (credentials -> token), cookies_sessions_csrf (cookie sessions), oauth2_pkce_flow (delegated login).
//!
//! Everything cryptographic is implemented from scratch with std only so you can SEE it, and checked against published test vectors:
//! SHA-1 / SHA-256 (the round constants are DERIVED from fractional parts of roots of primes, then the vectors prove them),
//! HMAC (RFC 2202/4231), PBKDF2-HMAC-SHA256 (RFC 7914 vectors), HOTP (RFC 4226 Appendix D) and TOTP (RFC 6238 Appendix B), base32.
//! DO NOT ship hand-rolled crypto: production uses `argon2` (Argon2id), `hmac`+`sha1`/`sha2`, `totp-rs`, `rand`/`getrandom` (OS CSPRNG;
//! this file uses a seeded xorshift ONLY so runs are deterministic). The lifecycle logic (tokens, lockout, rotation) is the real lesson.
//!
//! Password hashing choices: Argon2id is the default pick (OWASP minimum ~19 MiB memory, t=2, p=1; more memory is better; memory-hard
//! resists GPUs). scrypt is the alternative. PBKDF2-HMAC-SHA256 (OWASP: 600,000 iterations) is for FIPS environments. bcrypt truncates at
//! 72 bytes. The stored string encodes algorithm+params so you can raise cost later and rehash transparently on the next login.
//!
//! Cheat sheet (I want to ... -> use ...):
//!   store a password             -> memory-hard KDF + per-user random salt; encode params in the string; never SHA-256(pw)
//!   email-verify / reset token   -> 32 random bytes, hex; store ONLY sha256(token); single use; short expiry (verify 24h, reset 30m)
//!   compare secrets              -> `ct_eq` (constant time) for MACs/TOTP codes; random-token lookup by hash is fine
//!   avoid user enumeration       -> same response + same work for unknown email (dummy hash), "if that email exists..." on reset
//!   brute-force defence          -> per-account failure counter + exponential lock, plus per-IP throttling (backend_rate_limit_quota_middleware)
//!   session fixation             -> issue a NEW session id at login, delete the pre-login one
//!   after password change        -> kill all sessions + remember-me tokens
//!   remember-me                  -> selector:validator cookie, store hash(validator), rotate on use, theft = revoke all
//!   authenticator app            -> base32 secret, TOTP SHA-1 6 digits 30 s, accept +-1 step, remember last used counter (replay)
//!   recovery codes               -> 8-10 random codes, store hashes, each usable once, shown once
//!   upgrade hash params          -> `needs_rehash()` on successful login
//!
//! Read: OWASP Password Storage Cheat Sheet (https://cheatsheetseries.owasp.org/cheatsheets/Password_Storage_Cheat_Sheet.html),
//! RFC 6238 (https://www.rfc-editor.org/rfc/rfc6238), RFC 4226 (https://www.rfc-editor.org/rfc/rfc4226), RFC 8018 (PBKDF2) (https://www.rfc-editor.org/rfc/rfc8018).
//!
//! TRY NEXT:
//!   - [S] Change `LOCK_AFTER` to 3 and predict which assertions in `lifecycle()` fail; then run and check.
//!   - [S] Measure: time `pbkdf2_sha256` at 1k/10k/100k iterations on your machine; pick the count that costs ~250 ms.
//!   - [M] Add "TOTP step-up for sensitive actions": a session flag `mfa_at` that expires after 5 minutes; test with the virtual clock.
//!   - [M] Replace `Svc::rand_bytes` with reading /dev/urandom; keep a seeded mode for tests behind a trait (inject RNG).
//!   - [A] PROJECT: combine with backend_rate_limit_quota_middleware (per-IP + per-account throttle) and backend_authz_rbac_abac_policies (roles on the session).

// Read the modules from the bottom up: the primitives, then the account service in three parts. The store comes
// first, then the second factor, then the lifecycle (register, verify, log in, sessions, reset), whose login asks
// for that factor. The checks come last. Each module uses only the ones before it.
mod crypto; // SHA-1, SHA-256, HMAC, PBKDF2, HOTP and TOTP, hex and base32, all by hand
mod lifecycle; // register, verify, log in with lockout, sessions, remember-me, reset
mod mfa; // enrol TOTP, check a code or a recovery code, refuse a replay
mod service; // the SQLite store, the clock, password hashing, the policy, one-time tokens

pub mod checks;
