# cb-http-caching-conditional

HTTP caching and conditional requests, server and client. The server tags each body with a strong ETag and answers
304 when the client already has it. A small client cache keeps answers while they are fresh and asks again with the
tag once they are stale. The same tags guard writes: a PUT based on an old version gets 412, not a lost update. Byte
ranges let a broken download carry on where it stopped. It all runs against a real axum server on a loopback port.

This was once a single 1,300-line example file. It is now a crate with one module for each part, so you can read one
part at a time. The behaviour and the checks are the same as before. `src/lib.rs` keeps the original header: what
each validator and directive means, and what the example leaves out.

## Run it

From the `cookbook/` folder:

```sh
cargo run --release -p cb-http-caching-conditional   # run the checks and print the wire transcripts
cargo test --release -p cb-http-caching-conditional  # the same checks as tests, plus unit tests
```

The transcript is the same on every run: the port and the `Date` header are masked, and the cache's clock is a
number the checks move by hand.

## Reading order

Read the modules in the order a response is made and then reused. Each file uses only the files above it.

| File | Part |
|---|---|
| `src/sha256.rs` | SHA-256 and hex, by hand, only to make ETags. |
| `src/validators.rs` | Strong ETags, strict HTTP dates, `If-None-Match` (weak) and `If-Match` (strong), the 304 decision. |
| `src/server.rs` | The routes: one per lesson, from `Cache-Control` directives to ranges, a flaky download and guarded PUTs. |
| `src/cache.rs` | A private client cache on an injectable clock: fresh copies, revalidation, what is never stored. |
| `src/transcript.rs` | A loopback server with graceful shutdown, and a `curl -v` style printer. |

The checks have their own folder.

| File | What it holds |
|---|---|
| `src/checks/world.rs` | The server, its hit counters and a client that does not decode gzip. |
| `src/checks/edges.rs` | The hash, dates, tags and ranges at their edges, without a network. |
| `src/checks/validators.rs` | 1 and 2: 304 from a tag or a date, and each `Cache-Control` directive parsed. |
| `src/checks/cache.rs` | 3: the client cache, step by step, with the exact number of server hits. |
| `src/checks/negotiation.rs` | 4: `Vary`, content negotiation and gzip. |
| `src/checks/ranges.rs` | 5 and 6: 206, 416, multi-range, `If-Range`, and a download resumed twice. |
| `src/checks/preconditions.rs` | 7: create-only PUT, 428, 412 on a lost update, a cap on stored notes. |
| `tests/checks.rs` | The checks as tests, each section on a fresh server. |
| `src/main.rs` | The demo binary. |

Unit tests sit at the bottom of the module they test.

## Why the checks live in the library

The page tells readers to `cargo run` the crate and read its transcript. So the binary has to run the checks, and the
tests have to run the same ones. Both can only reach the library, so `src/checks/` lives there.

The binary runs every section against one server, as the single file did. Each section counts hits only on its own
routes, so the tests can give each section a fresh server and run them side by side.

`./study.sh http_caching_conditional --blank` empties the bodies in the four parts and keeps the checks and
`transcript.rs`, the plumbing they need.

## What is public

Only `checks`, with `World`, for the binary and the tests. The validators, the server and the cache are
`pub(crate)`: they show the rules, and a real service should use a maintained HTTP cache and file server.

## Dependencies

axum serves, tower-http compresses one route, futures-util builds the body that breaks mid-way, bytes holds bodies,
reqwest (with gzip) is the client, and tokio runs it all. The versions match the cookbook workspace, with the
features trimmed to what this crate uses.
