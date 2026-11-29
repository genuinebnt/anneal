# cb-query-compilation-data-centric-codegen

A query compiler with three back ends, raced against two interpreters. The plan is data, made at random at run time, so
each "compiled" engine really is a compiler: plan in, program out. All five engines must give the answer an independent
oracle gives, on every query.

This was once a single 2,400-line example file. It is now a crate with one module for each stage, so you can read one
engine at a time. The behaviour and the checks are the same as before. `src/lib.rs` keeps the original header: the
produce / consume idea, the three back ends, SQL NULL and what to read next.

## Run it

From the `cookbook/` folder:

```sh
cargo run --release -p cb-query-compilation-data-centric-codegen   # the demo query, every check, dispatch counts, throughput
cargo test --release -p cb-query-compilation-data-centric-codegen  # the same checks, one test each, plus unit tests
```

The throughput numbers depend on your machine. They are printed, never asserted.

## Reading order

Read the data model first, then the engines from the most dispatch to none.

| File | Stage |
|---|---|
| `src/plan.rs` | Tables, SQL values (`Option<i64>`), expressions with three-valued logic, and plans. |
| `src/runtime.rs` | What the engines share at run time: the GROUP BY state and the dispatch counters. |
| `src/oracle.rs` | The right answer: materialise everything, join with nested loops. |
| `src/optimizer.rs` | NULL-safe constant folding and predicate ordering (plus the unsound rule, behind a flag). |
| `src/volcano.rs` | Engine 1: one `next()` per tuple per operator. |
| `src/vectorized.rs` | Engine 2: one dispatch per batch. |
| `src/closures.rs` | Engine 3a: produce / consume to a tree of boxed closures. |
| `src/bytecode.rs` | Engine 3b: produce / consume to register bytecode and a `match` loop. |
| `src/codegen.rs` | Engine 3c: produce / consume to Rust source text, with a structural checker. |

The checks have their own files.

| File | What it holds |
|---|---|
| `src/corpus/random.rs` | Seeded random tables, expressions and plans for the differential test. |
| `src/corpus/bench.rs` | The two benchmark queries and the hand-written native loop. |
| `src/checks.rs` | The checks and the measurements. The binary and the tests both run them. |
| `tests/checks.rs` | One test for each check. |
| `tests/api.rs` | The public API, used the way a reader would use it. |
| `src/main.rs` | The demo binary. |

Unit tests sit at the bottom of the module they test.

The modules form a chain: each stage uses only the stages before it. The three compiled engines do not use each
other. They walk the plan the same way, and only what they emit differs, so you can compare them side by side.

## Why the checks live in the library

The page tells readers to `cargo run` the recipe and see every check pass. So the binary has to run the checks, and the
tests have to run the same ones. Both can only reach the library, so `src/checks.rs` lives there. Each check panics with
a clear message when something is wrong, and returns the counts the binary prints.

## What is public

Every stage is `pub(crate)`: visible to the other stages, not to the outside world. The public API is small:

- `checks`, with one function per check and the structs they return.
- `demo_join_source` and `demo_join_bytecode`, which give the demo query as Rust source and as a bytecode listing. They
  return text, so the plan types stay private.
