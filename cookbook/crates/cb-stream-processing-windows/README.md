# cb-stream-processing-windows

A stream processor in miniature. Records carry the time something happened, and they arrive out of order. The engine
groups them into event-time windows, decides with watermarks when a window is complete, and handles late data. It
takes aligned checkpoints, commits its output to a transactional sink, and survives crashes with exactly-once effects.

Everything runs on a deterministic simulator. A seeded scheduler picks one small step at a time, so every interleaving
and every crash can be replayed.

This was once a single 1,700-line example file. It is now a crate, with one module for each part, so you can read one
part at a time. The behaviour and the checks are the same as before. `src/lib.rs` keeps the original header: the
model, why the results are exact within the bound, what breaks it, and what to read next.

## Run it

From the `cookbook/` folder:

```sh
cargo run --release -p cb-stream-processing-windows   # run every check and print the report
cargo test --release -p cb-stream-processing-windows  # the same checks, one test each, plus unit tests
```

## Reading order

Read the engine in the order a record travels: what flows, the operators that consume it, the sink where the output
lands, then the runtime that moves everything along.

| File | Part |
|---|---|
| `src/model.rs` | Records, messages, the mergeable aggregate, window kinds and how a record is assigned to them, triggers, outputs and the `Operator` trait. |
| `src/window.rs` | The keyed window operator: lateness, early, on-time and late panes, and the retractions a session merge needs. |
| `src/join.rs` | The stream-stream interval join, with buffers the watermark evicts. |
| `src/sink.rs` | The transactional sink: it applies an epoch once, however often the commit is sent. |
| `src/runtime.rs` | Sources, bounded channels, the scheduler, aligned checkpoint barriers, two-phase commit, crash and recovery, and the seeded generator. |

The checks have their own folder. They are listed in the order the binary runs them.

| File | What it holds |
|---|---|
| `src/checks/mod.rs` | The list of checks the binary and the tests call. |
| `src/checks/generate.rs` | Seeded logs of out-of-order records, and random scenarios. |
| `src/checks/oracle.rs` | The oracles: a batch GROUP BY, and a brute-force replay of each operator's trace. |
| `src/checks/assigners.rs` | Hand-written cases: assigners, a session merge with retractions, the idempotent commit. |
| `src/checks/demos.rs` | Event time against processing time, latency against completeness, backpressure. |
| `src/checks/random.rs` | 1000 runs within the bound, 1000 beyond it, and the mutation check. |
| `src/checks/join.rs` | The interval join against a nested loop. |
| `tests/checks.rs` | One test for each check. |

Unit tests sit at the bottom of the module they test.

The modules form a chain. `model` uses nothing else. `window`, `join` and `sink` use only `model`. `runtime` uses
`model` and `sink`, and it is generic over the `Operator` trait, so it never names a concrete operator.

## Why the checks live in the library

The page tells readers to `cargo run` the recipe and see every check pass. So the binary has to run the checks, and the
tests have to run the same ones. Both can only reach the library, so the checks live in `src/checks/`. Each one
returns the lines it reports, and the binary prints them. The oracles also read the runtime's internals (each
operator's consumption trace, the sink's table), which only code inside the crate can do.

## What is public

Only `checks`. The engine is `pub(crate)`: a part is visible to the other parts, not to the outside world. It is a
simulator made to be read and tested, not a library to build on, so it keeps no public API to stay stable.
