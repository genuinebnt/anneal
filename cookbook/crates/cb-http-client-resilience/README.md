# cb-http-client-resilience

An HTTP client that survives a bad server. The server here is flaky on purpose: written by hand over TCP, it fails
on a script. It answers 500 or 429, answers late, drops the connection, or cuts a body short. The client, built on
reqwest, sets timeouts and retries only what is safe to send twice. It backs off with jitter, honours
`Retry-After`, and stops calling a dead service with a circuit breaker. It also caps its load, hedges a slow call,
reuses connections, resumes a broken download and refuses a body that is too large. The server counts what it saw,
so every claim is checked from the other side.

This was once a single 1,100-line example file. It is now a crate with one module for each part, so you can read one
part at a time. The behaviour and the checks are the same as before. `src/lib.rs` keeps the original header, with
the full list of techniques.

## Run it

From the `cookbook/` folder:

```sh
cargo run --release -p cb-http-client-resilience   # eleven sections, each with its wire transcript
cargo test --release -p cb-http-client-resilience  # the same sections as tests, plus unit tests
```

The server listens on a loopback port, which the transcript shows as `flaky.test`. Retry delays are recorded on a
virtual clock and slept for only a hundredth of their length, so the run is quick and the delays can be asserted.

## Reading order

Read the modules in the order a call meets them. Each file uses only the files above it.

| File | Part |
|---|---|
| `src/sha256.rs` | SHA-256 and hex, by hand, for the download's checksum. |
| `src/transcript.rs` | A `curl -v` style printer, with the server's port shown as a name. |
| `src/flaky.rs` | The flaky server: scripted failures, an in-flight gauge, big bodies, and a file served in ranges. |
| `src/retry.rs` | `Robust`: timeouts, retries with full jitter and `Retry-After`, idempotency. Then the circuit breaker. |
| `src/download.rs` | A download that resumes with `Range` and `If-Range` and checks a SHA-256, and a body size limit. |

The checks have their own folder.

| File | What it holds |
|---|---|
| `src/checks/mod.rs` | `World`: the server's address and its counters. |
| `src/checks/retries.rs` | 1 to 5: backoff, `Retry-After`, timeouts, broken connections, and what must not be retried. |
| `src/checks/breaker.rs` | 6: closed, open, half-open, closed, with the server's hit count after each call. |
| `src/checks/load.rs` | 7 and 8: a semaphore caps the requests in flight, and a hedged request beats a straggler. |
| `src/checks/transfers.rs` | 9 to 11: pooled connections, a resumed download, and the response size limit. |
| `tests/checks.rs` | The sections as tests, each group on a fresh server. |
| `src/main.rs` | The demo binary. |

Unit tests sit at the bottom of the module they test.

## Why the checks live in the library

The page tells readers to `cargo run` the crate and read its transcript. So the binary has to run the checks, and the
tests have to run the same ones. Both can only reach the library, so `src/checks/` lives there.

The binary runs every section against one server, as the single file did. Each section counts only its own script
names, or measures the change in a counter, so the tests can give each group a fresh server and run them side by side.

`./study.sh http_client_resilience --blank` empties the bodies in the client modules and keeps the checks, the flaky
server and the printer, the plumbing they run on.

## What is public

Only `checks`, with `World`, for the binary and the tests. The client parts are `pub(crate)`: they show the rules.
A real service would reach for maintained middleware (for example `reqwest-retry` or tower's retry and limit layers).

## Dependencies

reqwest (with `stream`) is the client, futures-util reads its body streams, serde_json writes the server's small JSON
answers, and tokio runs it all. The versions match the cookbook workspace, with the features trimmed to what this
crate uses.

## What changed in the split

The single file carried helpers it never called: an HMAC, a constant-time compare, base64url, a quiet switch for the
printer and a JSON reader for answers. They are gone. One `assert_eq!(..., true)` became `assert!(...)`, as clippy
asks.

Some checks used to time the run with a wall clock, which fails on a busy machine. They now prove the same thing
from what happened:

- **Timeout.** The slow answer hangs for 30 s, so only the per-attempt timeout (now 1 s) can end it. The check reads
  the client's record of why each attempt failed: exactly one `timeout`, then a success.
- **Hedge.** The first try hangs too, so the answer must come from the hedge. Its body says `request_no: 2`, and the
  server counted two requests. The printed line no longer quotes a time.
- **Concurrency.** `/gauge?hold=N` keeps requests waiting until N are in flight at once. So the server sees exactly 3
  with the limit and exactly 12 without it, whatever the scheduler does.
- **Pooling.** hyper hands a connection back to the pool from another task, so a request now and then opens a second
  one. The check asks for reuse (fewer connections than requests), not for exactly one connection.
