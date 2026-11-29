# cb-job-service-axum

A small job service for image-resize jobs, built on axum and tokio. Clients POST a job, poll it, list jobs page by
page, cancel it, and replay its event log over Server-Sent Events. Everything runs in-process through
`tower::ServiceExt::oneshot`, so there are no sockets and a run takes about a second.

This was once a single 1,300-line example file. It is now a crate, with one module for each layer of the service, so
you can read one layer at a time. The behaviour and the checks are the same as before. `src/lib.rs` keeps the
original header: how the service is built, and what to read next.

## Run it

From the `cookbook/` folder:

```sh
cargo run --release -p cb-job-service-axum   # walk through the scenarios, then every edge case
cargo test --release -p cb-job-service-axum  # the same checks, one test each, plus unit tests
```

The transcript goes to stdout and the logs to stderr. Some numbers in the transcript (the logical clock in
`created_at`) depend on how the workers were scheduled, so two runs can differ there.

## Reading order

Read the modules from the inside out: the error shape, the data, the workers, then the HTTP layer on top.

| File | Layer |
|---|---|
| `src/errors.rs` | `ApiError`: one JSON error shape with a stable `code` for every failure. |
| `src/domain.rs` | `Spec` and its validation, a job's status and event log, and the `Store` behind one lock. |
| `src/app.rs` | `App`, the shared state: one worker task per job, a semaphore, cancellation, panic isolation, shutdown. |
| `src/http.rs` | The router, the request-id middleware, and one handler per route. |

The checks have their own files.

| File | What it holds |
|---|---|
| `src/client.rs` | A small client: send a request with `oneshot`, print one line of transcript, wait for a status. |
| `src/scenarios.rs` | The walk through the API that the binary prints. One service from start to end. |
| `src/checks.rs` | The edge cases: shutdown, cancel and bad requests, each on its own small runtime. |
| `tests/checks.rs` | One test for the scenarios and one for each edge case. |
| `src/main.rs` | The binary: the scenarios, then every edge case in the old order. |

Unit tests sit at the bottom of the module they test.

The modules form a chain: each layer uses only the layers above it in the table. The worker (`run_job`) and `App`
stay in one file, because each needs the other: `App::submit` starts a worker, and a worker reports back through
`App`.

## Why the checks live in the library

The page tells readers to `cargo run` the project and see every check pass. So the binary has to run the checks, and
the tests have to run the same ones. Both can only reach the library, so `src/scenarios.rs` and `src/checks.rs` live
there and both call them. They also look inside the service (the store, the in-flight counter, the permits), which a
client of the HTTP API cannot.

The log lines name the module they come from (`job_service_axum::app`, `job_service_axum::http`), where the single
file printed `job_service_axum`.

## What is public

Everything except the checks is `pub(crate)`. A layer is visible to the other layers, but not to the outside world.
The public API is `scenarios::run_scenarios` and the edge cases in `checks`, which the binary and the tests need.
