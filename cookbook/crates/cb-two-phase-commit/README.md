# cb-two-phase-commit

Atomic commit: every participant of a transaction commits, or every one aborts.

Two-phase commit (2PC) runs here as a simulation. A coordinator and three participants exchange messages on a
deterministic event queue. The network loses and duplicates messages, and a crash can hit between any two protocol
steps. Each node keeps a write-ahead log, so a crash never changes a promise.

The simulation runs three flavours of 2PC (basic, presumed abort, presumed commit) and counts what each one forces
to disk. It shows how 2PC blocks when the coordinator is lost, and when cooperative termination helps. A small model
of three-phase commit (3PC) shows that it does not block on a crash, but splits its decision on a partition.

This was once a single 1,020-line example file. It is now a crate with one module per role, so you can read the
coordinator and the participants on their own. The behaviour and the checks are the same as before. `src/lib.rs`
keeps the original header: the protocol, why the logs matter, the flavours, 3PC and sagas.

## Run it

From the `cookbook/` folder:

```sh
cargo run --release -p cb-two-phase-commit   # the cost table, every crash point, blocking, random schedules, 3PC
cargo test --release -p cb-two-phase-commit  # the same checks, one test each, plus unit tests
```

The output is the same on every run. Time, the network and the crashes are all simulated from seeds.

## Reading order

| File | What it holds |
|---|---|
| `src/lib.rs` | The header, the module list, the timeouts and the seeded generator. |
| `src/log.rs` | The decision, the three flavours and what each must force, and the write-ahead log. |
| `src/sim/mod.rs` | The messages, the nodes' state, the event queue, the lossy network and the crash points. |
| `src/sim/coordinator.rs` | PREPARE, the votes, the commit point, re-sending the decision, inquiries, recovery. |
| `src/sim/participant.rs` | The promise behind a YES vote, applying the decision, asking while in doubt, recovery. |
| `src/sim/driver.rs` | The event loop with an atomicity check after every event, and what the checks read. |
| `src/three_pc.rs` | 3PC's states, a coordinator that crash-stops after any send, and the termination protocol. |
| `src/checks.rs` | Every check: cost, a crash at every step, blocking, random schedules, then 3PC. |
| `src/main.rs` | The binary: runs the checks in order. |
| `tests/checks.rs` | One test for each check. |
| `tests/api.rs` | The public API, used the way a reader would use it. |

Unit tests sit at the bottom of the module they test.

The coordinator and the participants call each other through the simulation: a message one sends is an event the
driver hands to the other. That loop is the protocol's shape, so the three files inside `sim/` share one `Sim`. Each
holds its own `impl Sim` block, and `sim/mod.rs` holds the state they share.

## Why the checks live in the library

The page tells readers to `cargo run` the recipe and read its tables. So the binary runs the checks, and the tests
run the same ones. Both can only reach the library, so the checks live in `src/checks.rs`. They print as they go and
panic with the old message when something is wrong.

## What is public

- `Flavour` and `Dec`, with the four rules a flavour answers: `coord_forces`, `part_forces`, `needs_ack` and
  `presumption`.
- `S3`, `three_pc` and `terminate`: run the 3PC model by hand.
- `NP`, the number of participants, which `three_pc`'s arrays use.
- `checks`, which the binary and the tests call.

The simulation is crate-only. Its crash plans, network settings and node states are fields the checks set and read
from inside the crate.
