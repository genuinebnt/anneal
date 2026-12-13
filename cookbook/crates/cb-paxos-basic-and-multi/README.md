# cb-paxos-basic-and-multi

Paxos in two parts, both inside one deterministic event queue. Part 1 is single-decree Paxos: proposers, acceptors and
learners agree on one value over a network that drops, duplicates, delays and reorders messages. Part 2 is
Multi-Paxos: one stable leader runs phase 1 once for every future log slot, then each command costs a single round
trip. A new leader recovers what may have been chosen and fills holes with no-ops.

This was once a single 1,235-line example file. It is now a crate, with one module for each part, so you can read one
part at a time. The behaviour and the checks are the same as before. `src/lib.rs` keeps the original header: the one
rule at the heart of Paxos, why it is safe, why progress is not guaranteed (FLP), and how Paxos differs from Raft.

## Run it

From the `cookbook/` folder:

```sh
cargo run --release -p cb-paxos-basic-and-multi   # part 1, then part 2, with the old file's headings
cargo test --release -p cb-paxos-basic-and-multi  # the same scenarios, one test each, plus unit tests
```

The output is the same on every run: every number comes from a seed.

## Reading order

Read the shared machinery first, then part 1, then part 2.

| File | What it holds |
|---|---|
| `src/lib.rs` | Ballots: a (round, proposer id) pair packed into one number, so they are totally ordered and unique. |
| `src/sched.rs` | The seeded xorshift, the `LOSSY` and `CALM` networks, and the event queue `Sched<E>` both parts use. |
| `src/roles.rs` | Part 1's roles: the acceptor and learner state machines, the proposer's state and the retry policies. |
| `src/single.rs` | Part 1's simulation and its checker: at most one value is ever chosen, and it never changes. |
| `src/multi.rs` | Part 2: replicas, phase 1 once for all slots, phase 2 per command, recovery, and the per-slot checker. |
| `src/checks.rs` | The scenarios: chaos schedules, amnesia caught, the scripted duel, contention, and the Multi-Paxos runs. |
| `src/main.rs` | The binary: runs the scenarios with the old file's headings. |
| `tests/checks.rs` | One test for each scenario. |

Unit tests sit at the bottom of the module they test.

The two parts share only `sched.rs` and the ballot helpers. Part 2 does not use part 1's roles: a Multi-Paxos replica
is acceptor, learner and possible leader at once, with one accepted value per slot.

## Why the checks live in the library

The page tells readers to `cargo run` the recipe and read its totals and its trace. So the binary has to run the
scenarios, and the tests have to run the same ones. Both can only reach the library, so the scenarios live in
`src/checks.rs`. They print as they go, exactly as the single file did.

## What is public

Only `checks`, with one function per scenario. The roles and the two simulations stay inside the crate, because they
are the thing to read, not an API to call.
