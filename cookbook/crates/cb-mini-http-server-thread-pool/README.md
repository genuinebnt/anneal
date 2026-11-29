# cb-mini-http-server-thread-pool

A small HTTP/1.1 server written from scratch on `std::net`, with no HTTP crate. An acceptor thread feeds a fixed pool
of workers through a bounded queue, and refuses with `503 Retry-After` when the queue is full. It parses requests
incrementally, keeps connections alive, handles pipelining, routes with path parameters and middleware, serves static
files, and exports Prometheus metrics. A load test compares it with a thread per connection and with tokio.

This was once a single 3,000-line example file. It is now a crate with one module for each part, so you can read one
part at a time. The behaviour and the checks are the same as before. `src/lib.rs` keeps the original header: the
architecture, the details that bite, and what to read next.

## Run it

From the `cookbook/` folder:

```sh
cargo run --release -p cb-mini-http-server-thread-pool   # run every check in order, then the load test
cargo test --release -p cb-mini-http-server-thread-pool  # the same checks, one test per section, plus unit tests
```

## Reading order

Follow a request through the server. Each module uses only the ones above it, with one exception, explained below.

| File | Part |
|---|---|
| `src/histogram.rs` | A lock-free, log-linear latency histogram. |
| `src/parser.rs` | The request, the limits, and the incremental parser: Incomplete, Done or Bad. |
| `src/response.rs` | Responses and the writer: fixed and streamed bodies, HEAD, and no CR or LF in a header. |
| `src/metrics.rs` | Counters, gauges and the histogram, in the Prometheus text format. |
| `src/router.rs` | Routes with `:param` and `*rest`, 404 and 405, and the middleware chain. |
| `src/static_files.rs` | `ETag`, `Last-Modified`, `Range`, and protection against path traversal. |
| `src/app.rs` | The demo app: its routes and middleware, and the test controls the checks use. |
| `src/server.rs` | The acceptor, the bounded queue, the worker pool, the 503 rejector, and graceful shutdown. |
| `src/connection.rs` | One connection: read, parse, route, write, keep-alive, timeouts, the lingering close. |
| `src/tokio_server.rs` | The same parser, router and writer on tokio, for the comparison. |
| `src/client.rs` | A blocking test client and the load generator. |

`server.rs` and `connection.rs` use each other. The server's workers run `serve_connection`, and a connection reads
the server's shared state: its config, its app and the flag that says it is stopping. They are two halves of one
part, kept in two files so that each stays short.

Then the checks. They print the same numbered sections as before.

| File | What it holds |
|---|---|
| `src/checks/mod.rs` | `check`, `wait_until` and other helpers, the static site on disk (`Fixture`), the panic hook. |
| `src/checks/building_blocks.rs` | [0] the parts on their own: histogram, parser limits at every cut, `Range`, the writer. |
| `src/checks/main_server.rs` | [1] to [7] on one server: routes, pipelining, bodies, errors, static files, streaming, metrics. |
| `src/checks/connections.rs` | [8] keep-alive and timeouts, and [11] graceful shutdown. |
| `src/checks/overload.rs` | [9] a saturated pool sheds load, and [10] a panicking handler. |
| `src/checks/load.rs` | [12] the load test of three servers. |
| `tests/checks.rs` | One test for each check. |
| `tests/api.rs` | The public API, used the way a reader would use it. |
| `src/main.rs` | The binary that runs every check in order. |

Unit tests sit at the bottom of the module they test.

## Why the checks live in the library

The page tells readers to `cargo run` the project and watch every `[ok]` line appear. So the binary has to run the
checks, and the tests have to run the same ones. Both can only reach the library, so `src/checks/` lives there. The
checks also need the server, the router and the test client, which are not public.

Sections [1] to [7] share one server and its clients, and section [7] reads the metrics that all the earlier
requests left behind. So they stay together, as one check that runs them in order. `tests/checks.rs` runs the
checks one at a time, as the binary does: several wait on timeouts of a few hundred milliseconds, and the load test
would crowd them.

## What is public

Only the two parts that work on their own:

- `parse_request`, `Parsed`, `Request`, `Limits` and `HttpError`: the incremental parser. Feed it the bytes you have,
  as often as you like.
- `Histogram`: record latencies from many threads, then ask for quantiles.
- `checks`, which the binary and the tests need.

The server, the router, the responses and the client stay `pub(crate)`. A part is visible to the other parts, but not
to the outside world.
