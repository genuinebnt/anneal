# cb-garbage-collectors

Five classic garbage collectors on one simulated heap: mark-sweep, incremental tri-colour marking, Cheney copying,
generational, and reference counting with a cycle collector. One oracle checks them all.

This was once a single 1,600-line example file. It is now a crate with one module per collector, so you can read one
collector at a time. The behaviour and the checks are the same as before. `src/lib.rs` keeps the original header: what
each collector does, why the oracle exists, and how Rust avoids all of this at compile time.

## Run it

From the `cookbook/` folder:

```sh
cargo run --release -p cb-garbage-collectors   # run every check, then measure pauses and throughput
cargo test --release -p cb-garbage-collectors  # the same checks, one test each, plus unit tests
```

## Reading order

Start with the heap model. Then read the collectors from the simplest to the most involved.

| File | What it holds |
|---|---|
| `src/heap.rs` | The object header, the `Heap` trait every collector implements, and the arena with its intrusive free list. |
| `src/mark_sweep.rs` | (a) Mark-sweep with an explicit mark stack, so a very long list cannot overflow the call stack. |
| `src/incremental.rs` | (b) Tri-colour marking in small slices, kept safe by Dijkstra's insertion write barrier. |
| `src/cheney.rs` | (c) Cheney semispace copying: forwarding pointers, a scan pointer, a compacted heap. |
| `src/generational.rs` | (d) A nursery and an old space, with a remembered set for old-to-young pointers. |
| `src/refcount.rs` | (e) Reference counting, which leaks cycles, plus trial deletion, which reclaims them. |

The checks have their own folder.

| File | What it holds |
|---|---|
| `src/checks/oracle.rs` | The model graph that never frees, and the lock-step walk that compares it with a heap. |
| `src/checks/mutator.rs` | The seeded random mutator, which drives a heap and the model together. |
| `src/checks/scenarios.rs` | One scripted scenario per collector: the case that collector exists for. |
| `src/checks/fuzz.rs` | The differential fuzz over every collector, and the runs with a barrier switched off. |
| `tests/checks.rs` | One test for each check. |
| `tests/api.rs` | The public API, used the way a reader would use it. |
| `src/main.rs` | The demo binary. It also prints the pause and throughput table. |

Unit tests sit at the bottom of the module they test.

Each collector uses only `heap.rs`. They never call each other. The checks use the collectors, never the other way
round.

## Why the checks live in the library

The page tells readers to `cargo run` the recipe and see every check pass. So the binary has to run the checks, and the
tests have to run the same ones. Both can only reach the library, so `src/checks/` lives there and both call it. A
scenario returns the line the demo prints, so the test can look at it too.

The pause and throughput table is not a check. Its timings depend on the machine and are never asserted, so it stays in
`src/main.rs`.

## What is public

Most of the crate is `pub(crate)`. The public API is small:

- `Heap`, `Ref`, `NIL`, `NF` and `View`: the interface a mutator sees.
- `MarkSweep`, `Incremental`, `Cheney`, `Generational` and `RefCount`, each with a `new` constructor, and
  `collectors()`, one of each.
- `checks`: what the binary and the tests run.

The object header (`Obj`) and the arena stay private. A mutator only ever sees a `View`: the tag, the payload and the
fields. So no outside code can flip a mark bit or a refcount by mistake.
