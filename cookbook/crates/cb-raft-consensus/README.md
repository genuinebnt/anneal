# cb-raft-consensus

Five Raft nodes in one thread. They elect leaders, replicate a log, repair it after a partition, and survive crashes
and restarts. A simulated network drops, delays, duplicates and reorders messages. All randomness comes from one
seeded generator, so a seed replays a whole schedule exactly. After every single event, a checker tests the safety
properties from Figure 3 of the Raft paper.

This was once a single 1,139-line example file. It is now a crate, with one module for each part, so you can read one
part at a time. The behaviour and the checks are the same as before. `src/lib.rs` keeps the original header: what
the nodes do, why a simulator finds bugs that real tests miss, and how each property holds.

## Run it

From the `cookbook/` folder:

```sh
cargo run --release -p cb-raft-consensus   # the annotated timeline, 500 chaos schedules, then the teeth check
cargo test --release -p cb-raft-consensus  # the same scenarios, one test each, plus unit tests
```

The output is the same on every run: every number comes from a seed.

## Reading order

Start with what a node holds, then the world around it, then the rules.

| File | What it holds |
|---|---|
| `src/lib.rs` | The cluster size, the majority, the heartbeat and election timeouts, and the batch size. |
| `src/protocol.rs` | Commands, log entries, the four messages, roles, the persistent state and the node. |
| `src/world.rs` | The seeded xorshift, network settings, the events in the queue, the `say!` trace macro and the counters. |
| `src/checker.rs` | The invariant checker: election safety, commit rules, state machine safety, leader completeness, log matching. |
| `src/sim.rs` | The simulator: the event queue, the lossy network, timers, crash, restart and partitions. |
| `src/raft.rs` | The Raft rules: stepping down, elections, becoming leader, AppendEntries on both sides, the commit rule. |
| `src/checks.rs` | The scenarios: the annotated timeline, 500 chaos schedules, and the same schedules with a broken voter. |
| `src/main.rs` | The binary: runs the scenarios with the old file's headings. |
| `tests/checks.rs` | One test for each scenario. |

Unit tests sit at the bottom of the module they test.

`sim.rs` and `raft.rs` both add methods to `Sim`. The event loop in `sim.rs` hands an election timeout or a message to
the rules in `raft.rs`, and the rules call back into `send` and `schedule`. That is the shape of a simulator: the files
are split by question (how does the world move? what does Raft do?), not by type.

## Why the checks live in the library

The page tells readers to `cargo run` the recipe and read its trace and totals. So the binary has to run the
scenarios, and the tests have to run the same ones. Both can only reach the library, so the scenarios live in
`src/checks.rs`. They print as they go, exactly as the single file did.

The teeth check needs a broken node. `Sim` has a `bug_ignore_log_check` field that only the crate can set, so no one
outside can build a broken cluster by accident.

## What is public

Only `checks`, with one function per scenario. The nodes, the simulator and the checker stay inside the crate, because
they are the thing to read, not an API to call.
