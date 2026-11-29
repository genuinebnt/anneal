# cb-cookies-sessions-csrf

Cookies, server-side sessions, signed cookies and CSRF protection, all written by hand. A cookie jar decides which
cookies a browser sends, by the rules of RFC 6265. A real axum app sets them, and a client with that jar logs in, makes
a CSRF-protected request, times out, and logs out. Every exchange is printed as a `curl -v` style transcript.

It all comes from one fact: cookies are ambient authority. The browser attaches them to every matching request,
including ones a hostile page triggers. Sessions and CSRF defences exist because of that.

This was once a single 1,400-line example file. It is now a crate with one module per idea, so you can read one at a
time. The behaviour and the checks are the same as before. `src/lib.rs` keeps the original header: what, why, how,
and what to read next.

## Run it

From the `cookbook/` folder:

```sh
cargo run --release -p cb-cookies-sessions-csrf   # the pure sections, then the five flows, with transcripts
cargo test --release -p cb-cookies-sessions-csrf  # the same sections, one test each, plus unit tests
```

## Reading order

Read from the bottom up. Each module uses only the ones above it.

| File | What it holds |
|---|---|
| `src/crypto.rs` | SHA-256, HMAC-SHA256, a constant-time compare, hex, base64url, random bytes from the OS. |
| `src/dates.rs` | HTTP dates for `Expires`: civil dates to days and back. |
| `src/cookie.rs` | One cookie: `Set-Cookie` serialization and parsing, and the request `Cookie` header. |
| `src/jar.rs` | The jar: what it stores, when a cookie expires, and which cookies a request carries (SameSite too). |
| `src/sessions.rs` | Signed values, CSRF tokens bound to a session, and sessions with rotation and two timeouts. |
| `src/app.rs` | The web app: first visit, login, `/me`, `/transfer`, logout, `/prefs`. |

Then the plumbing and the checks.

| File | What it holds |
|---|---|
| `src/transcript.rs` | A loopback server with graceful shutdown, and the transcript printer that redacts tokens. |
| `src/checks/mod.rs` | The browser with its jar, `Story`, the section list, and `run_through`. |
| `src/checks/pure.rs` | Sections 1 and 2: the jar rules and the SameSite table, sessions and signed values. |
| `src/checks/flows.rs` | Sections 3 to 7: first visit, login, CSRF, timeouts, logout. |
| `tests/checks.rs` | One test for each section. |
| `src/main.rs` | The binary that runs every section in order. |

Unit tests sit at the bottom of the module they test.

## Why the checks live in the library

The page tells readers to `cargo run` the project and read the transcripts. So the binary has to run the checks,
and the tests have to run the same ones. Both can only reach the library, so `src/checks/` lives there. The checks
also need the jar, the session store and the app, which are not public.

The flows share one server and one browser. Section 4 (flow 2) checks that login replaced the anonymous session id
of section 3 (flow 1),
and every later flow uses the cookies the earlier ones left in the jar. `Story` carries the browser and that id. So
`run_through(n)` runs sections 1 to `n` on a fresh server, and each test runs its own prefix.

## What is public

From `checks`, only `run_through`, `SECTIONS`, `jar_rules_demo` and `session_and_signing_demo`, which the binary and
the tests call. The flows, `flow` and `Story` stay `pub(crate)`: called alone, a flow would panic, because it needs
the state the earlier ones left. The jar, the cookie parser, the session store and the app stay
`pub(crate)`: they are the lesson, read in the files above.
