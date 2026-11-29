# cb-datalog-engine-semi-naive

A Datalog engine, the whole pipeline. Text goes in, and out comes the least set of facts closed under the rules. On the
way the program is parsed, checked for safety and split into strata, and then evaluated bottom-up, naive or
semi-naive, with hash indexes the join plans pick. A magic-set rewrite answers a goal without deriving everything.

This was once a single 1,500-line example file. It is now a crate with one module for each stage, so you can read one
at a time. The behaviour and the checks are the same as before. `src/lib.rs` keeps the original header: the seven
stages, the checks, what to read and what to try next.

## Run it

From the `cookbook/` folder:

```sh
cargo run --release -p cb-datalog-engine-semi-naive    # the worked programs, the rejections, 500 random programs, the chain
cargo test --release -p cb-datalog-engine-semi-naive   # the same checks, one test each, plus unit tests
```

Every number it prints is a count (facts, rounds, tuples read), so the output is the same on every machine.

## Reading order

Read the stages in the order a program goes through them.

| File | Stage |
|---|---|
| `src/program.rs` | The data model: interned symbols, terms, atoms, literals, rules and programs. |
| `src/parser.rs` | Stages 1 and 2: the lexer, the recursive-descent parser and the safety check. |
| `src/stratify.rs` | Stage 3: strict edges, the cycle test and the strata. |
| `src/relation.rs` | Storage: append-only relations, so delta and old are index ranges, with hash indexes. |
| `src/plan.rs` | Stage 5: greedy join plans. Their bound columns are the indexes the engine builds. |
| `src/eval.rs` | Stages 4 and 6: naive and semi-naive evaluation, stratum by stratum, and aggregates. |
| `src/magic.rs` | Stage 7: the magic-set rewrite for a goal. |

The checks have their own files.

| File | What it holds |
|---|---|
| `src/corpus/mod.rs` | The random program generator and the five worked programs. |
| `src/checks/oracle.rs` | The brute-force oracle: every variable assignment over the active domain. |
| `src/checks/mod.rs` | The checks and what they count. The binary and the tests both run them. |
| `tests/checks.rs` | One test for each check. |
| `src/main.rs` | The demo binary. |

Unit tests sit at the bottom of the module they test.

The modules form a chain: each stage uses only the stages above it in the table. `plan.rs` borrows `vars_of` from the
parser, because the safety check and the planner ask the same question: which variables does this literal bind?

## Why the checks live in the library

The page tells readers to `cargo run` the recipe and see every check pass. So the binary has to run the checks, and the
tests have to run the same ones. Both can only reach the library, so the checks live in `src/checks/`. Each check
panics with a clear message when something is wrong, and returns the counts the binary prints.

## What is public

Every stage is private, and its items are `pub(crate)`: visible to the other stages, not to the outside world. The
public API is only `checks`: one function per check, the structs they return and the constants they use.
