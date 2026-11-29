# cb-oauth2-pkce-flow

The OAuth 2.0 authorization code flow with PKCE, across three real axum servers on loopback. The transcripts name them
`app.test` (the client app, a backend for frontend), `as.test` (the authorization server) and `rs.test` (the resource
server). A hand-driven "browser" follows every redirect one hop at a time and prints it.

You see the happy path from `/start` to the notes API, scopes at the resource server, token expiry and refresh token
rotation, and then the attacks that must fail: a stolen code, a replayed code, a tampered `redirect_uri`, a forged
`state`, and a PKCE downgrade.

This was once a single 1,600-line example file. It is now a crate with one module per server, so you can read one
at a time. The behaviour and the checks are the same as before. `src/lib.rs` keeps the original header: the flow,
the attacks, and what to read next.

## Run it

From the `cookbook/` folder:

```sh
cargo run --release -p cb-oauth2-pkce-flow   # every section in order, with every hop of every redirect
cargo test --release -p cb-oauth2-pkce-flow  # the same sections, one test each, plus unit tests
```

## Reading order

Read the servers in the order they depend on each other. Each module uses only the ones above it.

| File | What it holds |
|---|---|
| `src/transcript.rs` | Named loopback servers, and `call`, which prints both sides of a request. The app uses it too. |
| `src/crypto.rs` | SHA-256, a constant-time compare, and base64url without padding. |
| `src/protocol.rs` | The client id, the lifetimes, the PKCE challenge, percent-encoding, the token generator, replies. |
| `src/auth_server.rs` | `/authorize`, login and consent, `/token` (codes and refresh rotation), `/introspect`. |
| `src/resource_server.rs` | The notes API: introspection on every call, 401 and 403 with `WWW-Authenticate`. |
| `src/client_app.rs` | The BFF: the verifier and `state` in a server-side session, the code exchange, one refresh. |

Then the checks.

| File | What it holds |
|---|---|
| `src/checks/browser.rs` | The three servers (`Env`), the browser that follows redirects, and whole logins. |
| `src/checks/mod.rs` | The test vector, starting the servers, `Story`, the section list, and `run_through`. |
| `src/checks/login.rs` | Sections 1 to 4: the happy path, scopes, rotation, reuse detection. |
| `src/checks/attacks.rs` | Sections 5 to 9: interception, replay, `redirect_uri`, `state`, and the other protocol checks. |
| `tests/checks.rs` | One test for each section. |
| `tests/api.rs` | The public API, used the way a reader would use it. |
| `src/main.rs` | The binary that runs every section in order. |

Unit tests sit at the bottom of the module they test.

## Why the checks live in the library

The page tells readers to `cargo run` the project and follow the redirects in the transcript. So the binary has to
run the checks, and the tests have to run the same ones. Both can only reach the library, so `src/checks/` lives
there. The checks also need the servers' state (the sessions, the notes, the clock), which is not public.

The sections build on each other. Section 3 refreshes the tokens of the login in section 1, and section 6 replays
the code that section 5 intercepted. `Story` carries those values from one section to the next. So
`run_through(n)` starts fresh servers and runs sections 1 to `n`, and each test runs its own prefix. A broken
section fails its own test and every later one.

## What is public

- `pkce_challenge`: the S256 code challenge of a verifier, `base64url(SHA-256(verifier))`.
- From `checks`, only `run_through`, `SECTIONS` and `pkce_test_vector`, which the binary and the tests call. The
  sections, `section` and `Story` stay `pub(crate)`: called alone, a section would panic, because it needs the state
  the earlier ones left.

The servers and their state stay `pub(crate)`.
