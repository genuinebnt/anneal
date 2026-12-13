# cb-pattern-match-compilation-decision-trees

A `match` means "the first arm whose pattern matches and whose guard holds". Running that definition literally
inspects the same parts of the value once per arm. A compiler turns the arms into a decision tree, or a
backtracking automaton, that inspects each part as few times as it can. The same machinery answers the two
questions a compiler warns about: is a case missing, and can an arm never be reached?

This crate builds both compilers on a clause matrix, shares equal subtrees into a DAG, and checks exhaustiveness and
redundancy by usefulness. Every compiled form is run against the naive matcher on every value of the type, and both
warnings are checked against brute force, on 3,000 random matches.

This was once a single 1,266-line example file. It is now a crate with one module per stage, so you can read one at
a time. The behaviour and the checks are the same as before. `src/lib.rs` keeps the original header: the matrix,
the column heuristics, ranges, or-patterns, and how rustc relates.

## Run it

From the `cookbook/` folder:

```sh
cargo run --release -p cb-pattern-match-compilation-decision-trees   # the report: warnings, classic matrices, the random table
cargo test --release -p cb-pattern-match-compilation-decision-trees  # the same checks, one test each, plus unit tests
```

## Reading order

Read the files in this order. Each one uses only the files above it.

| File | What it holds |
|---|---|
| `src/types.rs` | The type table, values, patterns, guards and arms. |
| `src/naive.rs` | Or-expansion and the naive matcher: the definition of `match`, used as the oracle. |
| `src/matrix.rs` | The clause matrix: specialise, default, and integer segments. |
| `src/tree.rs` | The compiled form: running it, its size, sharing it as a DAG, the "never retests" property. |
| `src/compile.rs` | The column heuristics, decision trees, and the backtracking automaton. |
| `src/usefulness.rs` | Usefulness: missing cases with a witness, redundant arms, printing patterns. |

The checks have their own folder.

| File | What it holds |
|---|---|
| `src/checks/mod.rs` | The list of checks and the seed. |
| `src/checks/inputs.rs` | The seeded generator, every value of a type up to a depth, random arms. |
| `src/checks/diagnostics.rs` | Warnings on ranges and guards; a guard that fails on an or-pattern's first alternative. |
| `src/checks/classic.rs` | Three booleans, list zip, the exponential disjoint pairs, red-black balance. |
| `src/checks/differential.rs` | 3,000 random matches against the naive matcher and brute force, and the size table. |
| `tests/checks.rs` | One test for each check, pinning the report's numbers. |
| `src/main.rs` | The binary: runs the checks in order and prints the report. |

Unit tests sit at the bottom of the module they test.

## Why the checks live in the library

The page tells readers to `cargo run` the recipe and read the report: the warnings, the node counts of each compiler,
and the tests per value. So the binary has to run the checks, and the tests have to run the same ones. Both can only
reach the library, so `src/checks/` lives there. Each check returns the text it reports, and `main` prints it.

## What is public

Only `checks`: the check functions, the generator `Rng` and its `SEED`. Patterns, the matrix, trees, the compilers
and usefulness are `pub(crate)` or private. `Matrix` and `Row` open their fields to the crate, because the compilers,
usefulness and the hand-written matrices in the checks all build and read them.
