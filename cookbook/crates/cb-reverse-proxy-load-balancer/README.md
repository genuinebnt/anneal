# cb-reverse-proxy-load-balancer

A real reverse proxy (`proxy.test`) in front of three real backends (`b1.test`, `b2.test`, `b3.test`), all axum
servers on loopback, with reqwest for the upstream leg. The backends echo what they received, so the transcript
shows both legs of a request: what the client sent, and what reached the backend.

It covers hop-by-hop headers, `X-Forwarded-*` and `Forwarded` (and why a backend must read them from the right),
request ids, streaming, four balancing strategies with exact distributions, active and passive health checks,
retries that are safe, timeouts, and the mapping of failures to 502, 503 and 504.

This was once a single 1,400-line example file. It is now a crate with one module per part, so you can read one at
a time. The behaviour and the checks are the same as before. `src/lib.rs` keeps the original header: the features,
the rules, and what to read next.

## Run it

From the `cookbook/` folder:

```sh
cargo run --release -p cb-reverse-proxy-load-balancer   # every section in order, with both legs
cargo test --release -p cb-reverse-proxy-load-balancer  # the same sections, one test each, plus unit tests
```

## Reading order

Follow a request from the client to a backend. Each module uses only the ones above it.

| File | What it holds |
|---|---|
| `src/transcript.rs` | Named loopback servers, and `call`, which prints both sides of a request. |
| `src/backends.rs` | The echo backends, their test controls (slow, failing, down) and a streaming route. |
| `src/strategy.rs` | The `Strategy` trait: round robin, least connections, smooth weighted, consistent hashing. |
| `src/upstream.rs` | Per-backend state, the forwarding mode, hop-by-hop headers, passive and active health. |
| `src/proxy.rs` | The handler: headers, request ids, buffering or streaming, retries, error mapping. |

Then the checks.

| File | What it holds |
|---|---|
| `src/checks/mod.rs` | The lab (`Lab`): three backends and a proxy, the section list, and `run_through`. |
| `src/checks/forwarding.rs` | Sections 1 to 5: both legs, hop-by-hop, `X-Forwarded-*` trust, request ids, streaming. |
| `src/checks/balancing.rs` | Section 6: the strategies, end to end and on their own. |
| `src/checks/health.rs` | Sections 7 and 8: active health checks, then retries, ejection, timeouts, error mapping. |
| `tests/checks.rs` | One test for each section. |
| `tests/api.rs` | The public API, used the way a reader would use it. |
| `src/main.rs` | The binary that runs every section in order. |

Unit tests sit at the bottom of the module they test.

## Why the checks live in the library

The page tells readers to `cargo run` the project and read both legs of each request. So the binary has to run the
checks, and the tests have to run the same ones. Both can only reach the library, so `src/checks/` lives there. The
checks also need the backends' controls and the proxy's counters, which are not public.

The sections share one lab. Section 1 expects the first request id, `req-0001`, and section 8 crashes b2 for good.
So `run_through(n)` starts a fresh lab and runs sections 1 to `n`, and each test runs its own prefix. The waits in
the checks are wide on purpose: a 300 ms upstream timeout against a backend that takes 900 ms, never "at least N
requests in T ms".

## What is public

- `real_client_ip`: what a backend should do with `X-Forwarded-For`. Walk it from the right and skip the proxies
  you operate; the first address left is the client.
- From `checks`, only `run_through` and `SECTIONS`, which the binary and the tests call. The sections, `section` and
  `Lab` stay `pub(crate)`: called alone, a section would panic, because it needs the state the earlier ones left.

The proxy, the strategies and the backends stay `pub(crate)`.
