# cb-alias-analysis-points-to

Can `*p` and `*q` name the same memory? Anything that reorders, hoists or removes a load or a store needs to know.
This crate answers it several ways on a small heap language, from coarse and fast to precise and slow.

Steensgaard unifies: one copy merges two points-to classes for good. Andersen keeps inclusions, solved on a graph
with a worklist, difference propagation and cycle elimination. Both can be field sensitive or not, and Andersen can
clone each callee per call site. The flow-sensitive analysis keeps a state per statement and makes strong updates.

A concrete interpreter checks all of them on 1,500 random programs: every real pointer must be in its abstract set,
and every real alias must be reported. The precision order between them is checked on every program too.

This was once a single 1,370-line example file. It is now a crate, with one module for each analysis, so you can read
one at a time. The behaviour and the checks are the same as before. `src/lib.rs` keeps the original header: the IR,
the analyses, how they are verified, and what Rust's `&mut` gives an optimiser for free.

## Run it

From the `cookbook/` folder:

```sh
cargo run --release -p cb-alias-analysis-points-to   # the report: four demos and three tables
cargo test --release -p cb-alias-analysis-points-to  # the same checks, one test each, plus unit tests
```

The scaling table prints times, which depend on the machine. Every other number in the report is the same on every
run.

## Reading order

Read the files in this order. Each one uses only the files above it.

| File | What it holds |
|---|---|
| `src/ir.rs` | The heap language, its builder, its line parser and printer, and the four kinds of callee. |
| `src/constraints.rs` | The four constraint kinds, made from a program with or without fields and contexts. |
| `src/steensgaard.rs` | Unification in a union-find: almost linear, and coarse. |
| `src/andersen.rs` | Inclusion on a constraint graph: the worklist, difference propagation, Tarjan cycle elimination. |
| `src/flow.rs` | Flow sensitivity: a state per statement, strong and weak updates, NULL tracked. |

The checks have their own folder.

| File | What it holds |
|---|---|
| `src/checks/mod.rs` | The list of checks. |
| `src/checks/generate.rs` | The seeded generator and random programs with calls and `if`. |
| `src/checks/soundness.rs` | The concrete interpreter, and the soundness and precision checks for one program. |
| `src/checks/demos.rs` | Four small programs, one per idea, where precision changes the answer. |
| `src/checks/tables.rs` | Precision over 1,500 programs, the cost of each solver at scale, and reorderable pairs. |
| `tests/checks.rs` | One test for each check, pinning the report's numbers (all but the times). |
| `src/main.rs` | The binary: runs the checks in order and prints the report. |

Unit tests sit at the bottom of the module they test.

## Why the checks live in the library

The page tells readers to `cargo run` the recipe and read the report: the demos' points-to sets and the three tables.
So the binary has to run the checks, and the tests have to run the same ones. Both can only reach the library, so
`src/checks/` lives there. Each check returns the text it reports, and `main` prints it. Each one seeds its own random
programs, so the tests can run them one at a time and still see the binary's numbers.

## What is public

Only `checks`: the seven check functions. The IR, the constraints and the three solvers are `pub(crate)` or private.
