# cb-webhooks-signatures

Webhooks end to end. A sender signs each event and delivers it over HTTP. A receiver checks the signature over the
raw bytes, refuses old or future timestamps, ignores repeats of an event it already took, and answers 2xx only once
the event is handed on. The sender retries with backoff and jitter, moves hopeless events to a dead-letter list, and
re-drives them later. Everything runs against a real axum server on a loopback port.

This was once a single 1,250-line example file. It is now a crate with one module for each part, so you can read one
part at a time. The behaviour and the checks are the same as before. `src/lib.rs` keeps the original header: the
header format, what the receiver must do, which statuses are retried, and why none of it is for production.

## Run it

From the `cookbook/` folder:

```sh
cargo run --release -p cb-webhooks-signatures   # run the checks and print the wire transcripts
cargo test --release -p cb-webhooks-signatures  # the same checks as tests, plus unit tests
```

The transcript is the same on every run. Time is a virtual clock, so the retries never sleep.

## Reading order

Read the modules in the order a webhook travels. Each file uses only the files above it.

| File | Part |
|---|---|
| `src/crypto.rs` | SHA-256, HMAC-SHA256 and hex, by hand, and a compare with no early exit. |
| `src/signature.rs` | The `t=...,v1=...` header: sign it, read it strictly, check the MAC, then the time window. |
| `src/receiver.rs` | The axum handlers: verify the raw bytes, dedupe by id under one lock, hand on, answer. And the naive handler that verifies a re-serialised body. |
| `src/sender.rs` | A fresh signature per attempt, which statuses are retried, backoff with jitter, the dead-letter list. |
| `src/transcript.rs` | A loopback server, and a `curl -v` style printer for one request and its answer. |

The checks have their own folder.

| File | What it holds |
|---|---|
| `src/checks/primitives.rs` | The hash and MAC against RFC 4231 and Python, the verifier against 4000 damaged headers. |
| `src/checks/receiver.rs` | A hand-off that fails, and two copies of one event at once. |
| `src/checks/world.rs` | What the eight sections share: the receiver and its gated worker, the server, the client, the clock, the sender. |
| `src/checks/delivery.rs` | 1 to 4: a signed delivery, a duplicate, seven attacks, why the raw bytes matter. |
| `src/checks/retries.rs` | 5 and 6: retries on the virtual clock, a lost ack, dead letters and a re-drive. |
| `src/checks/rotation.rs` | 7 and 8: two active secrets, a presigned request after the window, and the final count. |
| `tests/checks.rs` | The checks as tests. |
| `src/main.rs` | The demo binary. |

Unit tests sit at the bottom of the module they test.

## Why the checks live in the library

The page tells readers to `cargo run` the crate and read its transcript. So the binary has to run the checks, and the
tests have to run the same ones. Both can only reach the library, so `src/checks/` lives there.

The checks without a network are one test each. The eight sections over the server build on each other: section 6
counts the delays of section 5, and the last check counts every event processed so far. So they share one `World`,
and one test runs them in order, as the binary does.

`./study.sh webhooks_signatures --blank` empties the bodies in the four parts and keeps the checks and
`transcript.rs`, the plumbing they need.

## What is public

Only `checks`, with `World`, for the binary and the tests. The signer, the verifier, the receiver and the sender are
`pub(crate)`: hand-written crypto must not be a library anyone calls.

## Dependencies

axum serves, reqwest is the sender's client, serde_json builds and reads the bodies, and tokio runs it all. The
versions and features are the cookbook workspace's own, trimmed to what this crate uses.
