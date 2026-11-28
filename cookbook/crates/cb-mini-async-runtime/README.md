# cb-mini-async-runtime

A miniature tokio in safe Rust. It has tasks, join handles, a runtime on one thread and one on several threads that
steal work, timers, channels, a semaphore and a reactor on `mio`.

This was once a single 3,400-line example file. It is now a crate with one module for each part, so you can read one
part at a time. The behaviour and the checks are the same as before. `src/lib.rs` keeps the original header: the
architecture, the hazards each part guards against, and what to read next.

## Run it

From the `cookbook/` folder:

```sh
cargo run --release -p cb-mini-async-runtime   # run every check and print one row for each
cargo test --release -p cb-mini-async-runtime  # the same checks, one test each, plus unit tests
```

Two checks are about memory order. They can only fail on a model of weak memory, so under Miri they are the only
ones that run: `MIRIFLAGS=-Zmiri-seed=0 cargo +nightly miri run -p cb-mini-async-runtime`.

## Reading order

Read the runtime first. Each module uses only the ones above it.

| File | Part |
|---|---|
| `src/counters.rs` | What the checks count: polls, live tasks, live runtime threads. |
| `src/task.rs` | The task: a boxed future and its state machine in one atomic. Where lost wake-ups are prevented. |
| `src/join.rs` | How a task ends: the harness that catches panics, and the `JoinHandle` that hears of the result. |
| `src/timer.rs` | Two clocks (real and manual) and the deadlines, in a `BTreeMap`. |
| `src/reactor.rs` | The mio thread, the waiting list of each socket, and `poll_io`: try, register, check again. |
| `src/context.rs` | The current runtime in a thread local, so `spawn` and `sleep` need no handle. |
| `src/local.rs` | The runtime on one thread: one queue, driven by `block_on`. |
| `src/multi_thread.rs` | The runtime on several threads: a deque per worker, a shared queue, stealing, and shutdown. |
| `src/time.rs` | `sleep`, `timeout` and `interval`. |
| `src/combinators.rs` | `yield_now`, `join2`, `join_all` and `select2`. |
| `src/sync/mod.rs` | The sync primitives together, in the shape of `tokio::sync`. |
| `src/sync/oneshot.rs` | A oneshot channel whose receiver is a future. |
| `src/sync/mpsc.rs` | A bounded channel with backpressure through wakers. |
| `src/sync/semaphore.rs` | `Semaphore` and `Notify`. |
| `src/net.rs` | `TcpListener` and `TcpStream` on the reactor. |

Then the checks. Most drive the schedule themselves, through a waker or a test hook, so they need no luck.

| File | What it holds |
|---|---|
| `src/checks/mod.rs` | The report, the panic hook, and helpers: wakers that count or call back, a probe future. |
| `src/checks/scheduler.rs` | 100,000 tiny tasks, work stealing, racing wakes, fairness, the batch-move wake-up, memory order. |
| `src/checks/time.rs` | Timers on both clocks, timeout and select cancellation, dropped sleeps. |
| `src/checks/lifecycle.rs` | Panics, abort, panicking destructors, the order of an ending, shutdown. |
| `src/checks/sync.rs` | Channels, the semaphore, `Notify` and the combinators. |
| `src/checks/io.rs` | An echo server with 20 clients, and two waiters on one socket. |
| `src/checks/differential.rs` | Five programs run on tokio and on this runtime, with the same results. |
| `tests/checks.rs` | One test for each check. |
| `tests/api.rs` | The public API, used the way a reader would use it. |
| `src/main.rs` | The binary that runs every check and prints the table. |

Unit tests sit at the bottom of the module they test.

## Why the checks live in the library

The page tells readers to `cargo run` the project and see a table of passed checks. So the binary has to run the
checks, and the tests have to run the same ones. Both can only reach the library, so `src/checks/` lives there.

Many checks look inside the runtime: they count a timer's entries, build a runtime with a test hook, or poll a
socket's waiting list. That is why they sit inside the crate rather than in `tests/`.

The checks share global counters (live tasks, live threads), so `tests/checks.rs` runs them one at a time. After each
check it waits until nothing is left alive, as the binary checks once at the end.

## What is public

The public API is the runtime itself, in tokio's shape:

- `Runtime` (several threads) and `LocalRuntime` (one thread, with a `Clock` a test can move).
- `spawn`, `JoinHandle` and `JoinError`.
- `sleep`, `sleep_until`, `now_ns`, `timeout` and `interval`.
- `yield_now`, `join2`, `join_all` and `select2`.
- `oneshot`, `mpsc_channel`, `Semaphore` and `Notify`.
- `TcpListener` and `TcpStream`.
- The counters and `checks`, which the binary and the tests need.

The internals stay `pub(crate)`: tasks, the timer, the reactor and the schedulers. A stage is visible to the other
stages, but not to the outside world.
