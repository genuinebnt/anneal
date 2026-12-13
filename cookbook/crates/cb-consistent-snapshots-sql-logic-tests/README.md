# cb-consistent-snapshots-sql-logic-tests

How database engines are tested. A random query is cheap, but knowing its right answer is not. This crate builds a
small SQL engine twice, a naive reference and an optimised engine with two real kinds of optimiser bug you can switch
on. Then it tests them four ways: sqllogictest scripts, differential testing, TLP and NoREC. A failing case is shrunk
to a tiny repro, and a coverage-guided fuzzer shows why mutating interesting queries beats generating fresh ones.

This was once a single 1,500-line example file. It is now a crate with one module for each part, so you can read one
at a time. The behaviour and the checks are the same as before. `src/lib.rs` keeps the original header: the oracle
problem, the injected bugs, reduction, coverage, what to read and what to try next.

## Run it

From the `cookbook/` folder:

```sh
cargo run --release -p cb-consistent-snapshots-sql-logic-tests    # every check, the bugs found and their repros
cargo test --release -p cb-consistent-snapshots-sql-logic-tests   # the same checks, one test each, plus unit tests
```

Every number it prints is a count, so the output is the same on every machine.

## Reading order

Read the engine first, then the ways of testing it.

| File | Stage |
|---|---|
| `src/sql.rs` | Values with NULL, expressions with three-valued logic, SELECT and the statements. |
| `src/parser.rs` | A lexer and a Pratt parser for the SQL subset. |
| `src/engine.rs` | Storage, the reference engine, and the optimised engine with its injected bugs. |
| `src/runner.rs` | The sqllogictest-style runner, the result hash and completion mode. |
| `src/oracles.rs` | The automatic oracles: differential, TLP and NoREC. |
| `src/reduce.rs` | Delta debugging over the rows, then predicate shrinking. |
| `src/fuzz.rs` | Coverage-guided mutation campaigns. |

The checks have their own files.

| File | What it holds |
|---|---|
| `src/corpus/mod.rs` | The seeded generator, and random databases and queries over a two-table schema. |
| `src/corpus/script.rs` | The hand-written sqllogictest script. |
| `src/checks/mod.rs` | The checks and what they found. The binary and the tests both run them. |
| `tests/checks.rs` | One test for each check. |
| `src/main.rs` | The demo binary. |

Unit tests sit at the bottom of the module they test.

The modules form a chain: each one uses only the ones above it in the table, plus the corpus. The reducer needs the
schema and the fuzzer needs the random generators, so both read `src/corpus/`. Nothing in the engine knows it is
being tested.

## Why the checks live in the library

The page tells readers to `cargo run` the recipe and see every check pass. So the binary has to run the checks, and the
tests have to run the same ones. Both can only reach the library, so the checks live in `src/checks/`. Each check
panics with a clear message when something is wrong, and returns what the binary prints.

## What is public

Every module is private, and its items are `pub(crate)`: visible to the other modules, not to the outside world. The
public API is only `checks`: one function per check, the structs they return and the constants they use.
