# cb-rest-api-patterns

One small `/v1/items` API on a real axum server, and a client that walks through the decisions a production API has
to get right. Every request is printed as a `curl -v` style transcript, and every answer is checked.

It covers pagination that survives writes, filters behind a whitelist, ETags and `If-Match`, the two PATCH formats
(written by hand), idempotency keys, 202 Accepted for long work, 207 bulk results, two ways to version, `_links`, and
errors as `application/problem+json`.

This was once a single 1,600-line example file. It is now a crate with one module per topic, so you can read one at
a time. The behaviour and the checks are the same as before. `src/lib.rs` keeps the original header: the patterns,
the limits, and what to read next.

## Run it

From the `cookbook/` folder:

```sh
cargo run --release -p cb-rest-api-patterns   # every section in order, with its transcripts
cargo test --release -p cb-rest-api-patterns  # the same sections, one test each, plus unit tests
```

## Reading order

Follow a request into the API. Each module uses only the ones above it.

| File | What it holds |
|---|---|
| `src/patch.rs` | JSON Merge Patch and JSON Patch over JSON Pointers, with limits on operations, growth and depth. |
| `src/store.rs` | The item and the store, validation, ETags, `_links`, `If-Match`, and the problem+json replies. |
| `src/pagination.rs` | Offset pagination with filters and sorting, and cursor pagination with an opaque cursor. |
| `src/items.rs` | POST with `Idempotency-Key`, conditional GET, PUT, PATCH by media type, idempotent DELETE. |
| `src/jobs.rs` | 202 Accepted with a status resource, and a bulk create that answers 207. |
| `src/versioning.rs` | `/v1` against `/v2`, and the same URL versioned by `Accept`. |
| `src/lib.rs` | `app()`, the router that joins them. |

Then the plumbing and the checks.

| File | What it holds |
|---|---|
| `src/transcript.rs` | A loopback server with graceful shutdown, and `call`, which prints both sides of a request. |
| `src/checks/mod.rs` | The demo server and client (`Demo`), the section list, and `run_through`. |
| `src/checks/pagination.rs` | Sections 1 to 3: offset under writes, cursors, the whitelist. |
| `src/checks/updates.rs` | Sections 4 to 6: ETags and PUT, merge patch, JSON Patch. |
| `src/checks/lifecycle.rs` | Sections 7 to 12: POST, DELETE, 202, 207, versioning, links. |
| `src/checks/hostile.rs` | Section 13: hostile input, including patches built to exhaust memory or the stack. |
| `tests/checks.rs` | One test for each section. |
| `tests/api.rs` | The public API, used the way a reader would use it. |
| `src/main.rs` | The binary that runs every section in order. |

Unit tests sit at the bottom of the module they test.

## Why the checks live in the library

The page tells readers to `cargo run` the project and read the transcripts. So the binary has to run the checks,
and the tests have to run the same ones. Both can only reach the library, so `src/checks/` lives there.

The sections share one server and build on each other. Section 1 inserts item 11, section 2 expects it, and section
4 expects item 1 to still be at version 1. So `run_through(n)` starts a fresh server and runs sections 1 to `n`.
Each test runs its own prefix. A broken section fails its own test and every later one, and the first failure
points at it.

## What is public

- `app()`: the whole API as an axum `Router`, seeded with ten items. Serve it on any listener.
- `merge_patch` and `json_patch`, with `MAX_PATCH_OPS`, `MAX_PATCH_GROWTH` and `MAX_DOC_DEPTH`. They work on any
  `serde_json::Value`, so you can reuse them outside this API.
- From `checks`, only `run_through` and `SECTIONS`, which the binary and the tests call. The sections, `section` and
  `Demo` stay `pub(crate)`: called alone, a section would panic, because it needs the state the earlier ones left.

The store, the handlers and the transcript helpers stay `pub(crate)`.
