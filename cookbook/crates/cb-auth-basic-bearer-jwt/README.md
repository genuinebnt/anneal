# cb-auth-basic-bearer-jwt

Authentication on the wire: four schemes behind one axum server. HTTP Basic with its 401 challenge, API keys stored
hashed, opaque bearer tokens (RFC 6750), and a JWT (RFC 7519, HS256) written from scratch and checked by an axum
extractor. Every exchange is printed as a `curl -v` style transcript, with the credentials redacted.

The classic JWT attacks are mounted and rejected: `alg:none`, algorithm confusion, a tampered payload, expired and
not-yet-valid tokens, the wrong audience or issuer, an unknown `kid`. One rule runs through all of it: the verifier
decides how a token is checked, never the token.

This was once a single 1,350-line example file. It is now a crate with one module per part, so you can read one at a
time. The behaviour and the checks are the same as before. `src/lib.rs` keeps the original header: what, why, how,
and what to read next.

## Run it

From the `cookbook/` folder:

```sh
cargo run --release -p cb-auth-basic-bearer-jwt   # the JWT rules, then every scheme over HTTP, with transcripts
cargo test --release -p cb-auth-basic-bearer-jwt  # the same sections, one test each, plus unit tests
```

## Reading order

Read from the bottom up. Each module uses only the ones above it.

| File | What it holds |
|---|---|
| `src/crypto.rs` | SHA-256, HMAC-SHA256, a constant-time compare, hex, base64url and standard base64, OS random bytes. |
| `src/jwt.rs` | HS256 encoding, verification in the safe order, and a deliberately broken verifier to compare with. |
| `src/service.rs` | The users, hashed keys and tokens, the key ring, the 401 challenge, and the `Claims` extractor. |
| `src/routes.rs` | One route per scheme, the token and refresh endpoints, the access log, and the router. |

Then the plumbing and the checks.

| File | What it holds |
|---|---|
| `src/transcript.rs` | A loopback server with graceful shutdown, and the transcript printer that redacts credentials. |
| `src/checks/mod.rs` | Starting the service, `Story`, the section list, and `run_through`. |
| `src/checks/jwt_rules.rs` | Section 1: the JWT rules and attacks, with no server, and the timing leak of a naive compare. |
| `src/checks/schemes.rs` | Sections 2 to 4: Basic, API keys, opaque tokens. |
| `src/checks/jwt_http.rs` | Sections 5 to 8: the extractor, 403 against 401, refresh rotation, the access log. |
| `tests/checks.rs` | One test for each section. |
| `src/main.rs` | The binary that runs every section in order. |

Unit tests sit at the bottom of the module they test.

## Why the checks live in the library

The page tells readers to `cargo run` the project and read the transcripts. So the binary has to run the checks,
and the tests have to run the same ones. Both can only reach the library, so `src/checks/` lives there. The checks
also need the service's state and the JWT internals, which are not public.

The HTTP sections share one server. Section 6 reuses ann's token from section 5, and section 8 checks that none of
the earlier tokens and passwords reached the access log. `Story` carries the two tokens. So `run_through(n)` runs
sections 1 to `n` on a fresh server, and each test runs its own prefix.

## What is public

From `checks`, only `run_through`, `SECTIONS` and `jwt_unit_tests`, which the binary and the tests call. The HTTP
sections, `section` and `Story` stay `pub(crate)`: called alone, a section would panic, because it needs the state
the earlier ones left. The JWT code, the extractor and the routes stay `pub(crate)`:
they are the lesson, read in the files above. For real services use a maintained crate such as `jsonwebtoken`, and
pin the allowed algorithm per key.
