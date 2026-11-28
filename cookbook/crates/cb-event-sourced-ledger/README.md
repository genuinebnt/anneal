# cb-event-sourced-ledger

A bank ledger that never stores a balance. It stores what happened, and works out everything else from that: balances,
daily totals, transfers in flight. A seeded simulation runs several writers at once and checks that all the parts
agree.

This was once a single 1,900-line example file. It is now a crate, with one module for each part, so you can read one
part at a time. The behaviour and the checks are the same as before. `src/lib.rs` keeps the original header: what the
ledger promises, its limits and what to read next.

## Run it

From the `cookbook/` folder:

```sh
cargo run --release -p cb-event-sourced-ledger   # run every check, print what the demos show, then "OK"
cargo test --release -p cb-event-sourced-ledger  # the same checks, one test each, plus unit tests
```

## Reading order

Read the modules in the order the data flows: a command comes in, becomes events, is stored, and is then read back
by everything else.

| File | Part |
|---|---|
| `src/util.rs` | A seeded random generator, CRC-32 and FNV-1a. Small tools std does not have. |
| `src/domain.rs` | Events, commands and the account. `decide` is pure, `evolve` is pure and total. |
| `src/stored.rs` | The stored envelope around an event, schema numbers, and upcasting old shapes on read. |
| `src/store.rs` | The `EventStore` trait and the in-memory store, with optimistic concurrency. |
| `src/file_store.rs` | The file store: checksummed frames, torn ends versus damage, write-ahead, poisoning. |
| `src/ledger.rs` | The command side: load, decide, append. Command ids for retries, and snapshots. |
| `src/projections.rs` | The query side (CQRS): read models with a checkpoint, rebuildable from position 0. |
| `src/reactor.rs` | The process manager that finishes a transfer on the target, or sends the money back. |
| `src/outbox.rs` | The outbox relay (at least once) and a consumer that dedupes by event id. |
| `src/sim.rs` | Interleaved writers, a flaky reactor and relay, and `verify`, which checks every invariant. |

The checks have their own files.

| File | What it holds |
|---|---|
| `src/demos.rs` | The demos the binary prints: basics, upcasting, a stale writer, crash recovery. |
| `src/checks.rs` | The edge-case checks and the big seeded runs. The binary and the tests both run them. |
| `tests/checks.rs` | One test for each check and demo. |
| `src/main.rs` | The binary: every check in the old order, then `OK`. |

Unit tests sit at the bottom of the module they test.

The modules form a chain: each part uses only the parts above it in the table. `domain` knows nothing about storage,
and the stores know nothing about accounts beyond decoding an event.

## Why the checks live in the library

The page tells readers to `cargo run` the project and see every check pass. So the binary has to run the checks, and
the tests have to run the same ones. Both can only reach the library, so `src/checks.rs` and `src/demos.rs` live
there and both call them.

The crash-recovery demo writes a real file. It uses a folder named after the process id under the system's temp
folder, so two runs at once never share a file, and it removes the folder at the end.

## What is public

Everything except the checks is `pub(crate)`. A part is visible to the other parts, but not to the outside world. The
public API is just `checks` and `demos`, which the binary and the tests need. A real ledger crate would make
`Ledger`, `EventStore` and the domain types public; here they stay private so that each file shows only what its
neighbours use.
