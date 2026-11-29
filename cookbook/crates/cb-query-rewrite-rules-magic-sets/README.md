# cb-query-rewrite-rules-magic-sets

A miniature of the rewrite phase in IBM's Starburst optimizer. A query is a tree of boxes. Small, local rules
rewrite it: view merging, pushdown, join and DISTINCT elimination, outer-join simplification, EXISTS unnesting.
A scheduler runs the rules to a fixpoint. Then the same idea of "only compute what the query asks for" appears as
magic sets, on a recursive query and on a correlated COUNT view.

Every rewrite is checked the hard way. An executor runs the query before and after on 500 random databases, and the
rows must be the same.

This was once a single 1,400-line example file. It is now a crate with one module for each stage, so you can read
one idea at a time. The behaviour and the checks are the same as before. `src/lib.rs` keeps the original header:
the box model, the rule classes, why the guards matter, and what to read next.

## Run it

From the `cookbook/` folder:

```sh
cargo run --release -p cb-query-rewrite-rules-magic-sets   # the demos before and after, then every check
cargo test --release -p cb-query-rewrite-rules-magic-sets  # the same checks, one test each, plus unit tests
```

Work is counted in rows the executor visits, so every number the demo prints is the same on every machine.

## Reading order

Read the model first, then the semantics, then the rules and what runs them.

| File | Stage |
|---|---|
| `src/qgm.rs` | The catalog (three tables with keys and foreign keys) and the Query Graph Model: boxes, quantifiers, predicates, builders, EXPLAIN. |
| `src/exec.rs` | The executor. It defines what "the same result" means: NULL logic, outer padding, EXISTS, DISTINCT. |
| `src/rules.rs` | The twelve rewrite rules, one function each, and one rule that is broken on purpose. |
| `src/scheduler.rs` | Rule classes run to a fixpoint, with a pass cap as the termination guard. |
| `src/magic.rs` | Magic sets: the recursive ancestor query and a correlated COUNT view. |

The checks have their own files.

| File | What it holds |
|---|---|
| `src/corpus/demos.rs` | The hand-written demo queries, one per rewrite. |
| `src/corpus/random.rs` | The seeded generator, random databases and random query graphs. |
| `src/checks.rs` | The checks. The binary and the tests both run them. |
| `tests/checks.rs` | One test for each check. |
| `tests/api.rs` | The public API, used the way a reader would use it. |
| `src/main.rs` | The demo binary. |

Unit tests sit at the bottom of the module they test.

The modules form a chain: each one uses only the modules above it. The rules never call each other. That is the
point of the design: each rule is local and can be tested alone, and only the scheduler knows the order.

## Why the checks live in the library

The page tells readers to `cargo run` the recipe and read the demos and the counts. So the binary has to run the
checks, and the tests have to run the same ones. Both can only reach the library, so `src/checks.rs` lives there.
Each check panics with a clear message when something is wrong, and returns what the binary prints.

## What is public

Only `checks`, with one function per check and the structs they return. The demo queries come back as EXPLAIN
text, so the model types stay private. Every stage is `pub(crate)`: visible to the other stages, not to the outside
world.
