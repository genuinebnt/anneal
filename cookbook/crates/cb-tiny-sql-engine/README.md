# cb-tiny-sql-engine

A tiny SQL engine that keeps its tables in memory. It runs CREATE TABLE, INSERT and SELECT with WHERE, GROUP BY,
ORDER BY and LIMIT, over INT, TEXT and BOOL columns, with SQL's rules for NULL. A seeded property test compares it
against a plain Rust oracle on 800 random tables.

This was once a single 1,700-line example file. It is now a crate, with one module for each stage of the pipeline,
so you can read one stage at a time. The behaviour and the checks are the same as before. `src/lib.rs` keeps the
original header: the pipeline, the NULL rules, the limits and what to read next.

## Run it

From the `cookbook/` folder:

```sh
cargo run --release -p cb-tiny-sql-engine   # run a short SQL script, then every check
cargo test --release -p cb-tiny-sql-engine  # the same checks, one test each, plus unit tests
```

## Reading order

The stages run in this order, and that is the best order to read them in.

| File | Stage |
|---|---|
| `src/value.rs` | Values, types and errors, and the compiler-style caret rendering of a parse error. |
| `src/lexer.rs` | Lex: bytes to tokens, each with its byte span. |
| `src/ast.rs` | The syntax tree: expressions, select items, statements. |
| `src/parser.rs` | Parse: recursive descent for statements, Pratt binding powers for expressions, nesting limits. |
| `src/bind.rs` | Bind: column names to indices and static types. Then evaluation with three-valued logic. |
| `src/operators.rs` | Execute: the volcano operators, each pulling rows from its child. |
| `src/planner.rs` | Plan: a `Select` becomes a tree of operators. |
| `src/database.rs` | The catalog and `execute`, which runs one statement from text to result. |

The checks have their own files.

| File | What it holds |
|---|---|
| `src/corpus/oracle.rs` | Random tables, and random predicates that print as SQL and also evaluate in plain Rust. |
| `src/checks.rs` | The hand-checked queries, the error cases, the regressions and the property tests. |
| `tests/checks.rs` | One test for each check. |
| `tests/api.rs` | The public API, used the way a reader would use it. |
| `src/main.rs` | The demo binary: a short SQL script, a syntax error, then every check. |

Unit tests sit at the bottom of the module they test.

The modules form a chain: each stage uses only the stages above it in the table. The parser knows nothing about
tables, and the operators know nothing about SQL text.

## Why the checks live in the library

The page tells readers to `cargo run` the project and see every check pass. So the binary has to run the checks, and
the tests have to run the same ones. Both can only reach the library, so `src/checks.rs` lives there and both call it.
The checks look inside the engine (they build a plan and count who shares a table's rows), which the public API does
not allow.

## What is public

Most of the crate is `pub(crate)`. A stage is visible to the other stages, but not to the outside world. The public
API is what a program that embeds the engine needs:

- `Database` runs statements: `execute` returns an `Output`, and `query` returns just the rows.
- `Value`, `Row`, `SqlError` and `Span` are what results and errors are made of.
- `render_table` prints a result, and `render_error` prints an error with its caret line.
- `checks` is what the binary and the tests run.
