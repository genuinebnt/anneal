# cb-cors-security-headers

CORS from first principles, then the rest of a browser-facing service's armour. A CORS layer written by hand runs on
one axum server, and tower-http's `CorsLayer` with the same settings runs on another. The two are compared header by
header on ten scenarios. A small model of the browser shows who enforces what: the server runs every request it
gets, and the browser only decides whether script may read the answer. Then a hardened server adds security headers,
a body limit, timeouts and `Retry-After`.

This was once a single 1,100-line example file. It is now a crate with one module for each part, so you can read one
part at a time. The behaviour and the checks are the same as before. `src/lib.rs` keeps the original header: what
makes a request simple, and why CORS is not access control.

## Run it

From the `cookbook/` folder:

```sh
cargo run --release -p cb-cors-security-headers   # run the checks and print the wire transcripts
cargo test --release -p cb-cors-security-headers  # the same checks as tests, plus unit tests
```

The transcript is the same on every run: the port, the `Date` header and token-like values are masked, and the rate
window runs on a clock the checks move by hand.

## Reading order

Read the modules in the order the header tells the story. Each file uses only the files above it.

| File | Part |
|---|---|
| `src/transcript.rs` | A loopback server with graceful shutdown, and a `curl -v` style printer. |
| `src/app.rs` | The inner API both CORS servers wrap, the three origins, and a virtual clock. |
| `src/cors.rs` | CORS by hand as axum middleware, and tower-http's `CorsLayer` built from the same settings. |
| `src/browser.rs` | What the browser enforces: when it sends a preflight, and when script may read the answer. |
| `src/hardening.rs` | Security headers, a body limit, 408 and 504 timeouts, and `Retry-After` with HTTP dates by hand. |

The checks have their own folder.

| File | What it holds |
|---|---|
| `src/checks/mod.rs` | `World`: the three servers, two apps and a client. |
| `src/checks/cors.rs` | A simple request and a preflight, then the two CORS layers compared on ten scenarios. |
| `src/checks/browser.rs` | The browser model on real answers, a cross-origin write that still ran, and a refused wildcard. |
| `src/checks/hardening.rs` | The security headers, the body limit, the timeouts, and a client that honours `Retry-After`. |
| `tests/checks.rs` | The checks as tests, each on fresh servers. |
| `src/main.rs` | The demo binary. |

Unit tests sit at the bottom of the module they test.

## Why the checks live in the library

The page tells readers to `cargo run` the crate and read its transcript. So the binary has to run the checks, and the
tests have to run the same ones. Both can only reach the library, so `src/checks/` lives there.

The binary runs every check against one set of servers, as the single file did. The tests give each check fresh
servers, so the write count and the rate window start at zero.

`./study.sh cors_security_headers --blank` empties the bodies in the four parts and keeps the checks and
`transcript.rs`, the plumbing they need.

## What is public

Only `checks`, with `World`, for the binary and the tests. The layers are `pub(crate)`: they show the rules, and a
real service should use tower-http's maintained layers.

## Dependencies

axum serves, tower-http supplies `CorsLayer` and the limit, header and timeout layers, reqwest (with `stream`) is the
client, futures-util builds a streamed upload, bytes holds bodies, serde_json writes the JSON answer, and tokio runs
it all. The versions match the cookbook workspace, with the features trimmed to what this crate uses.

## What changed in the split

The checks take the client and the servers by reference now, so clippy's fixes dropped a few `&` and wrote the
heading row's last column into its format string.

The timeout check no longer times the run with a wall clock. The slow handler sleeps 30 s and the client gives up
after 5 s, so a 408 or a 504 can only come from a timeout layer that cut the handler off.
