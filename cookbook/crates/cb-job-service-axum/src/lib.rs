//! CAPSTONE 06 (axum): an in-process image-resize job service (idempotent API, workers, SSE, graceful shutdown)
//! LEVEL: capstone
//! Use in: any "submit work over HTTP, run it in the background, watch it" service.   Run: cargo run --release -p cb-job-service-axum
//!
//! WHAT: a small job service for image-resize jobs. Clients POST a job, poll it, list jobs page by page, cancel it,
//! and replay its event log over Server-Sent Events. Everything runs in-process and is driven through
//! `tower::ServiceExt::oneshot`, so there are no sockets and the example is fast and deterministic.
//! WHY: it combines recipes axum_router_state (router state), axum_errors (error type), axum_sse_replay (SSE replay), axum_middleware (middleware), axum_idempotency
//! (idempotency) and worker_pool (worker pool) into the shape real services have.
//! HOW:
//!  * `App` is cheap-to-clone shared state (`Arc<Inner>`): job store behind a mutex (it also holds a logical clock, a
//!    counter, so timestamps are deterministic, and the "closed" flag), a `Semaphore` that bounds concurrency, and a
//!    `watch` count of unfinished jobs.
//!  * Each job gets one tokio task. It waits for a permit (or for cancellation), runs the resize in a CHILD task so a
//!    panic surfaces as a `JoinError` and becomes `failed`, and `select!`s on a `watch` channel for cancellation.
//!    An accepted cancel always wins: the job ends `cancelled`, a job still queued never starts, and an aborted child
//!    is awaited before the job is reported and its slot is freed.
//!  * Every state change appends to a per-job event log (ids 1, 2, 3, ...). SSE replays the entries after
//!    `Last-Event-ID` and then ends the response. It does NOT follow a running job: a client must reconnect.
//!  * `ApiError` gives every error, including unknown routes, wrong methods and extractor rejections on these routes,
//!    one JSON shape with a stable machine-readable `code`.
//!  * Shutdown closes the store (a new key gets 503, a retry of a known key still gets its job), waits until no job is
//!    unfinished and reports counts. It only watches a counter, so any number of callers may wait, and dropping the
//!    future (say, after a timeout) stops no job.
//! COMMON USES: thumbnail/transcode pipelines, report generation, webhook delivery, import/export jobs, CI-style
//! runners; patterns: idempotency keys for safe retries, cursor pagination, outbox/event-log replay, bulkheads
//! (semaphore), panic isolation, cooperative cancellation, drain before exit (no signal handling here).
//! Read: https://docs.rs/axum/latest/axum/ https://tokio.rs/tokio/tutorial https://stripe.com/blog/idempotency

// The header above is copied from the old file and is the page's text, so its layout stays as it was. Clippy reads its
// bullet list as Markdown and would want the lines after the list indented.
#![allow(clippy::doc_lazy_continuation)]

// Read the modules from the inside out: errors (one error shape), domain (jobs and the store), app (shared state and the
// workers), http (the router and the handlers). Then client, the small test client the scenarios and checks use.
mod app; // App, the workers, cancellation and shutdown
mod client; // oneshot requests and a printed transcript, for the checks
mod domain; // Spec, Status, Job, Store: the data and its rules
mod errors; // ApiError and its JSON shape
mod http; // the router, the request-id middleware, the handlers

pub mod checks;
pub mod scenarios;
