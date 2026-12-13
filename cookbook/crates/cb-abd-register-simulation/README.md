# cb-abd-register-simulation

A replicated register (the ABD algorithm) inside one deterministic simulator. Replicas keep a value with a timestamp.
Clients read and write it in two phases through a network that drops, duplicates, delays and partitions, and disks
that a crash can interrupt. Every random choice is one entry on a tape, so a run can be replayed from its seed, or
from an edited tape. A linearizability checker judges each run. Seven planted bugs must each be found, replayed and
shrunk to a handful of operations.

This was once a single 1,148-line example file with two modules, `lin` and `dst`. It is now a crate. The checker is
still one module, and the simulator is one module per part, so you can read one part at a time. The behaviour and the
checks are the same as before. `src/lib.rs` keeps the original header: the algorithm, the two rules that are easy to
get wrong, and the limits.

## Run it

From the `cookbook/` folder:

```sh
cargo run --release -p cb-abd-register-simulation   # the six checks of the old main, with their report
cargo test --release -p cb-abd-register-simulation  # the same checks, one test each, plus unit and API tests
```

One line can change between runs (usually 6), on purpose: how many different traces seed 3 gives when a `HashMap`
decides the order of the resends. Rust randomizes each map's iteration order, and that is what the check shows.

## Reading order

Start with the checker, because it needs nothing else. Then the tape, then the simulated system.

| File | What it holds |
|---|---|
| `src/lib.rs` | The module list and the public API. |
| `src/lin.rs` | The linearizability checker: a sequential model, a history, a memoised search, and the register model. |
| `src/tape.rs` | The tape of choices: record a fresh run, replay an edited one, read 0 after the end. |
| `src/config.rs` | The seven planted bugs, the run's settings, and the world each run draws from its tape. |
| `src/sim.rs` | Timestamps, messages, events, replicas, clients, the run's record, and the faulty network. |
| `src/client.rs` | The client's side: two phases for a read and a write, majorities, and the writer's timestamp. |
| `src/events.rs` | What each event does (deliveries, disk writes, timeouts, crashes, partitions), and the replica's side. |
| `src/run.rs` | One run from a tape, one run from a seed, and the checker's verdict. |
| `src/shrink.rs` | The shrinker: delete stretches, zero stretches, lower single choices, while the run still fails. |
| `src/checks.rs` | The checks of the old `main`: zero means no fault, replay, hash order, 6000 seeds, regressions, bugs. |
| `src/main.rs` | The binary: runs the checks in the old order. |
| `tests/checks.rs` | One test for each check. |
| `tests/api.rs` | The public API, used the way a reader would. |

Unit tests sit at the bottom of the module they test.

`sim.rs`, `client.rs` and `events.rs` each add methods to `Sim`. An event lands in `events.rs`, which hands replies
to the client in `client.rs`, which sends through the network in `sim.rs`. The files are split by question, not by
type.

## What is public

Only what `src/main.rs` and `tests/` use is public:

- `lin`: the checker, with `Model`, `Op`, `Verdict`, `check` and the `Register` model. It works on any history.
- `Config` (all its fields, so a test can write `..Config::default()`), `Bugs::only` to switch on one planted bug, and
  `Tape::replay` to run an edited tape.
- `run`, `run_seed`, `verdict` and `fails`, and the `Run` they return. Of a run, only `trace_hash` and `tape` are
  public: enough to replay it and compare.
- `checks`, which the binary and the tests run.

The rest stays inside the crate: the simulator itself (messages, replicas, clients, the world), the shrinker, the
bug names and switches, how a fresh tape draws, and a run's counters, which only the checks read. Three of those
counters (`crashes`, `partitions`, `tape_len`) no check reads at all; they stay in the record for a reader at a
debugger, marked `#[expect(dead_code)]`.
