# cb-plan-cache-multiplan-trial

The production plumbing around an optimizer, on a two-table engine. Optimising is expensive, so plans are reused.
Statistics change, so a reused plan can go stale or a new one can be worse. This crate shows how real engines cope:

- a **plan cache** keyed by a normalised fingerprint, invalidated exactly when what a plan depends on changes;
- **plan baselines**, which compare a new plan with the old one and roll back a regression;
- a **multi-plan trial**, MongoDB style, which races the candidate plans instead of trusting statistics;
- **UDF optimisation**: inlining, batching, memoising, and a cost annotation that runs the expensive UDF last;
- **hints**, which change the plan but never the answer.

This was once a single 1,400-line example file. It is now a crate with one module for each stage, so you can read
one idea at a time. The behaviour and the checks are the same as before. `src/lib.rs` keeps the original header:
the work units, each mechanism, why it matters, and what to read next.

## Run it

From the `cookbook/` folder:

```sh
cargo run --release -p cb-plan-cache-multiplan-trial   # every check, each printing its section of the report
cargo test --release -p cb-plan-cache-multiplan-trial  # the same checks, one test each, plus unit tests
```

Every number in the report is executed work counted by the engine, so the report is the same on every machine.

## Reading order

Read the engine first, then the plumbing around it. Each file uses only the files above it.

| File | Stage |
|---|---|
| `src/catalog.rs` | Tables T and U, sorted indexes, sampled statistics, ANALYZE, and the schema and statistics versions. |
| `src/query.rs` | Predicates, hints, the SQL text of a query, and its fingerprint. |
| `src/optimizer.rs` | The cost-based choice of access path and build side, and the executor that counts work. |
| `src/cache.rs` | The plan cache and its version checks. |
| `src/trial.rs` | The multi-plan trial: racers, quanta, first past the post, the budget rule. |
| `src/udf.rs` | UDF bodies, inlining with constant folding, and a scan with four call strategies. |

The checks have their own files, one per section of the report.

| File | What it holds |
|---|---|
| `src/checks/caching.rs` | Sections 1 to 3: fingerprints, cached against fresh plans, scripted invalidation. |
| `src/checks/baselines.rs` | Section 4: plan baselines after a biased ANALYZE. |
| `src/checks/trial.rs` | Section 5: the trial against cost-based plans on 500 workloads. |
| `src/checks/udfs.rs` | Section 6: UDF semantics and strategies. |
| `src/checks/hints.rs` | Section 7: hints. |
| `tests/checks.rs` | One test for each section. |
| `src/main.rs` | The demo binary. |

Unit tests sit at the bottom of the module they test.

## Why the checks live in the library

The page tells readers to `cargo run` the recipe and read the tables. So the binary has to run the checks, and the
tests have to run the same ones. Both can only reach the library, so `src/checks/` lives there. Each check prints
its section of the report as it goes, and panics with a clear message when something
is wrong. Under `cargo test` the printing is captured.

## What is public

Only `checks`, with one function per section. Every stage is `pub(crate)`: visible to the other stages, not to the
outside world.
