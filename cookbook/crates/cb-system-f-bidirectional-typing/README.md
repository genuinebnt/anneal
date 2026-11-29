# cb-system-f-bidirectional-typing

Two type checkers for System F with records and subtyping, each checked against the other. The CORE checker needs
every lambda annotated, so it is simple enough to trust. The BIDIRECTIONAL checker of Dunfield and Krishnaswami needs
annotations only where a lambda takes a polymorphic argument. It fills in the rest with existential variables, kept
in an ordered context.

The core comes with a small-step evaluator, so it can be tested by progress and preservation. The bidirectional
checker must accept every core term once its annotations are erased. Free theorems and a Liskov test check the
subtyping from the outside.

This was once a single 1,970-line example file. It is now a crate, with one module for each layer, so you can read
one at a time. The behaviour and the checks are the same as before. `src/lib.rs` keeps the original header: the three
layers, subtyping and variance, free theorems and how Rust differs.

## Run it

From the `cookbook/` folder:

```sh
cargo run --release -p cb-system-f-bidirectional-typing   # the report: every check, with what it found
cargo test --release -p cb-system-f-bidirectional-typing  # the same checks, one test each, plus unit tests
```

## Reading order

Read the files in this order. Each one uses only the files above it.

| File | What it holds |
|---|---|
| `src/types.rs` | Types: substitution without capture, equality up to renaming, printing. |
| `src/terms.rs` | Terms: substitution of types and of terms, printing. |
| `src/parser.rs` | A lexer and parser for terms and types, so tests can be written as text. |
| `src/core.rs` | Part A, the core: subtyping, synthesis of fully annotated terms, and small-step evaluation. |
| `src/dk/mod.rs` | Part B, the bidirectional checker: the ordered context and its rules. |
| `src/dk/subtype.rs` | Subtyping with existentials, and instantiating an existential. |
| `src/dk/typing.rs` | The two modes: check `e <= A` and synthesise `e => A`. |

The checks have their own folder.

| File | What it holds |
|---|---|
| `src/checks/mod.rs` | The list of checks, the seed, and the big stack they run on. |
| `src/checks/generate.rs` | The seeded generator and type-directed generation of terms. |
| `src/checks/suites.rs` | Programs that must be accepted or rejected, and the parser round trip. |
| `src/checks/subtyping.rs` | Width, depth and variance; both checkers agree; Liskov substitutability. |
| `src/checks/semantics.rs` | Progress and preservation, and free theorems. |
| `src/checks/differential.rs` | Part C: erased terms must check at their core type. |
| `tests/checks.rs` | One test for each check, plus one that replays the report's seeded run. |
| `src/main.rs` | The binary: runs the checks in order and prints the report. |

Unit tests sit at the bottom of the module they test.

## Why the checks live in the library

The page tells readers to `cargo run` the recipe and read the report: the accepted and rejected programs, and the
counts of each random test. So the binary has to run the checks, and the tests have to run the same ones. Both can
only reach the library, so `src/checks/` lives there. Each check returns the text it reports, and `main` prints it.

The old file drew every random term from one generator, in order, on a thread with a 128 MiB stack. The binary still
does both. `on_check_stack` runs a check on such a thread and re-raises a panic, so a failed check fails its test.

## What is public

Only `checks`: the check functions, the generator `Rng` and its `SEED`, and `CHECK_STACK` with `on_check_stack`.
Types, terms, the parser and both checkers are `pub(crate)` or private. Inside `dk`, the child modules reach the
context's private helpers because a child module sees its parent's private items.
