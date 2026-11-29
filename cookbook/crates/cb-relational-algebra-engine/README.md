# cb-relational-algebra-engine

The relational model and its algebra, small enough to read in one sitting. A relation is a schema plus a bag of
rows. Plans are trees of operators: select, project, rename, distinct, the bag set operators, every kind of join,
division and grouping. A type checker rejects bad predicates before anything runs. Equivalence rules rewrite a
naive plan into a fast one, the way a SQL planner's logical phase does.

Every claim is checked. The operators are compared with independent naive versions, and every rewrite must keep
the bag result on 500 random databases.

This was once a single 1,350-line example file. It is now a crate with one module for each stage, so you can read
one idea at a time. The behaviour and the checks are the same as before. `src/lib.rs` keeps the original header:
the operators, SQL translated by hand, the rules, bags against sets, and what to read next.

## Run it

From the `cookbook/` folder:

```sh
cargo run --release -p cb-relational-algebra-engine   # every check, then the naive and the optimized plan
cargo test --release -p cb-relational-algebra-engine  # the same checks, one test each, plus unit tests
```

## Reading order

Read the model first, then the operators, then the rules. Each file uses only the files above it.

| File | Stage |
|---|---|
| `src/relation.rs` | Values, types, schemas, and a relation as a bag of rows; the canonical form bags are compared in. |
| `src/expr.rs` | Typed expressions: the type checker and the evaluator. |
| `src/plan.rs` | One variant per operator, the tree printer, and the output schema of every plan. |
| `src/eval.rs` | The evaluator, under bag semantics, with a count of the rows every operator emits. |
| `src/rules.rs` | The equivalence rules and the bottom-up optimizer. |

The checks have their own files.

| File | What it holds |
|---|---|
| `src/checks/random.rs` | Seeded random databases, and the plans each rule must fire on. |
| `src/checks/oracles.rs` | The operators against naive oracles, the type checker, bags against sets. |
| `src/checks/rewrites.rs` | Every rewrite on 500 random instances, and the optimizer demo. |
| `tests/checks.rs` | One test for each check. |
| `src/main.rs` | The demo binary. |

Unit tests sit at the bottom of the module they test.

## Why the checks live in the library

The page tells readers to `cargo run` the recipe and read the plans and counts. So the binary has to run the
checks, and the tests have to run the same ones. Both can only reach the library, so `src/checks/` lives there.
Each check prints its part of the report as it goes, and panics with a clear message
when something is wrong. Under `cargo test` the printing is captured.

## What is public

Only `checks`, with one function per part of the report. Every stage is `pub(crate)`: visible to the other stages,
not to the outside world.

Two operators of the expression language, `Or` and `Sub`, carry `#[allow(dead_code)]`. The checker and the
evaluator handle them and the unit tests use them, but no check builds one, so the compiler would call them dead.
