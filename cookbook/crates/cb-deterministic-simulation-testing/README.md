# cb-deterministic-simulation-testing

A whole three-node Raft key-value store inside one thread. There is no real clock, network or disk. Time is a
counter, the network is an event queue, and the disk is a struct. Every random choice comes from one seeded
generator, so a seed replays the same run, bit for bit. Two bugs are planted on purpose. The simulator must find
each one, replay it, and shrink its schedule until no single event can be removed.

This was once a single 1,458-line example file. It is now a crate, with one module for each part, so you can read one
part at a time. The behaviour and the checks are the same as before. `src/lib.rs` keeps the original header: the
idea, the simulated world, buggify, the fault plan, the checks, the limits and the planted bugs.

## Run it

From the `cookbook/` folder:

```sh
cargo run --release -p cb-deterministic-simulation-testing   # the four checks of the old main, with their report
cargo test --release -p cb-deterministic-simulation-testing  # the same checks, one test each, plus unit tests
```

The output is the same on every run: every number comes from a seed.

## Reading order

Start with the seed and the world, then the system under test, then the tools that judge it.

| File | What it holds |
|---|---|
| `src/lib.rs` | The cluster size, the end of the fault plan (`T_END`), the stop time, the probe, and the bug variants. |
| `src/plan.rs` | The seeded xorshift and the fault plan: client operations, crashes, partitions and heals. |
| `src/state.rs` | Log entries, the durable state, messages, events, nodes, clients, the recorded history and the report. |
| `src/sim.rs` | The simulator's core: the event queue, the trace hash, `buggify` and the first violation. |
| `src/disk.rs` | The network and the disk: fsync tickets, "persist, then reply", failed fsyncs, torn writes, crash, restart. |
| `src/raft.rs` | Raft's own steps: ticks, elections, becoming leader, sending entries, the commit rule and applying. |
| `src/handlers.rs` | Every message a node receives, including the two planted bugs. |
| `src/clients.rs` | Clients: leader hints, timeouts, retries, and the history the checker reads. |
| `src/event_loop.rs` | The main loop, the external events from the plan, log matching and liveness. |
| `src/linearizability.rs` | The linearizability checker over the client history, one key at a time. |
| `src/driver.rs` | One run, the delta-debugging shrinker, a plan's description and the bug hunt. |
| `src/checks.rs` | The checks: determinism, 2000 correct seeds, unique history stamps, and the bugs found and shrunk. |
| `src/main.rs` | The binary: runs the checks in the old order. |
| `tests/checks.rs` | One test for each check. |

Unit tests sit at the bottom of the module they test.

From `sim.rs` to `event_loop.rs`, every file adds methods to `Sim`. The event loop calls the handlers, the handlers
call Raft's steps, and those call back into the network and the disk. That is the shape of a simulator: the files
are split by question (how do messages and writes move? what does Raft do? what do clients see?), not by type.

## Why the checks live in the library

The page tells readers to `cargo run` the recipe and read its report. So the binary has to run the checks, and the
tests have to run the same ones. Both can only reach the library, so the checks live in `src/checks.rs`. They print
as they go, exactly as the single file did.

## What is public

Only `checks`, with one function per check. The simulator, the planted bugs and the shrinker stay inside the crate,
because they are the thing to read, not an API to call.
