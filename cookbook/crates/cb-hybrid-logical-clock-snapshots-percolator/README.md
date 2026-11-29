# cb-hybrid-logical-clock-snapshots-percolator

Two ways to run transactions across rows or shards without a two-phase-commit coordinator that everyone waits for.

- **Percolator** lets the client drive. The store has only single-row atomicity. The commit of one primary row is the
  commit point of the whole transaction, and anyone who meets a stale lock recovers it by asking that primary row.
- **Calvin** agrees on the order of transactions first. Every replica then executes the same log deterministically,
  so they all reach the same state with no vote and no deadlock.

Both run on 2000 random schedules against an oracle, and injected bugs must be caught.

This was once a single 1,300-line example file. It is now a crate with a folder for each system, so you can read one
part of a protocol at a time. The behaviour and the checks are the same as before. `src/lib.rs` keeps the original
header: the protocols step by step, and what was verified.

## Run it

From the `cookbook/` folder:

```sh
cargo run --release -p cb-hybrid-logical-clock-snapshots-percolator   # run every check, then print the tables
cargo test --release -p cb-hybrid-logical-clock-snapshots-percolator  # the same checks, one test each, plus unit tests
```

The output is the same on every run. Clients, crashes, pauses and the replicas' thread scheduler are all simulated
from seeds, so no real thread or clock is involved.

## Reading order

Start with Percolator, from the bottom up.

| File | What it holds |
|---|---|
| `src/lib.rs` | The header, the shared `Ts` and `Key` types, the starting balance and the seeded generator. |
| `src/percolator/mod.rs` | What Percolator is, and what it exports. |
| `src/percolator/store.rs` | Rows with DATA, LOCK and WRITE columns, the timestamp oracle, and `resolve`: lazy crash recovery. |
| `src/percolator/client.rs` | The client as a state machine, one RPC per step: read, prewrite, commit the primary, the secondaries. |
| `src/percolator/sim.rs` | Random schedules that start, crash, pause and step clients, and the recovery after them. |
| `src/percolator/oracle.rs` | The post-hoc oracle: atomicity, snapshot reads, first-committer-wins, conservation of money. |

Then Calvin.

| File | What it holds |
|---|---|
| `src/calvin/mod.rs` | What Calvin is, and what it exports. |
| `src/calvin/procedures.rs` | The requests, their declared lock sets, and the stored procedures (with OLLP restarts). |
| `src/calvin/lock_manager.rs` | Per-key FIFO lock queues, filled strictly in sequence order. |
| `src/calvin/sequencer.rs` | Cut requests into logged epochs, and run the serial oracle. |
| `src/calvin/replica.rs` | Run the log with a random thread schedule, and crash and replay from a checkpoint. |

The checks have their own folder.

| File | What it holds |
|---|---|
| `src/checks/mod.rs` | The list of checks the binary and the tests call. |
| `src/checks/percolator.rs` | The crash sweep, the write-skew demo, 2000 schedules, and the three injected bugs. |
| `src/checks/calvin.rs` | 2000 logs on three replicas (one crashes), and the injected ordering bug. |
| `src/main.rs` | The binary: runs the checks in order and prints what they return. |
| `tests/checks.rs` | One test for each check. |
| `tests/api.rs` | The public API, used the way a reader would use it. |

Unit tests sit at the bottom of the module they test.

Inside each folder, a module uses only the ones above it in the table. The two systems never use each other.

## Why the checks live in the library

The page tells readers to `cargo run` the recipe and read its tables. So the binary has to run the checks, and the
tests have to run the same ones. Both can only reach the library, so the checks live in `src/checks/`. Each returns
the lines it reports, and the binary prints them.

The checks need to see inside: the rows, the client's state, the replica's completion order. So the modules inside
`percolator` and `calvin` are `pub(crate)`, and so are the fields the checks read. Code outside the crate sees only
what `lib.rs` re-exports.

## What is public

- `Store`, with the single-row operations a client uses: `timestamp`, `read`, `snapshot_value`, `prewrite`,
  `commit_primary` and `commit_secondary`. `Lock` comes with `read`. The rows are private, and so is `resolve`
  (recovery is the store's business, and the checks reach it from inside the crate).
- `Bug`, `run_percolator`, `PRun` and `verify_percolator`: run a random schedule, with or without a bug, and judge it.
- `Request`, `Outcome`, `Db`, `initial_db` and `execute`: Calvin's stored procedures. The lock sets, the lock
  manager, the sequencer and the replicas are crate-only: the checks drive them.
- `Ts`, `Key`, `INITIAL`, and `checks`, which the binary and the tests need.
