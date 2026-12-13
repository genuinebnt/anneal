# cb-dataflow-analysis-framework

A generic monotone dataflow framework and six classic analyses built on it. An analysis is a lattice, a join, a
bottom, a boundary value, a transfer function and a direction. The worklist solver takes any of them and finds the
least fixpoint. The six analyses fill the classic table: forward and backward, may and must, plus constant
propagation and signs, which are not bit vectors.

Every analysis is checked the same way on random CFGs. All three worklist orders must agree. The answer must be a
fixpoint, and the transfer functions must be monotone. And it must be sound against a concrete interpreter: at every
step of a real run, the concrete state lies inside the abstract fact. A deliberately buggy liveness proves the
checker can fail.

This was once a single 1,389-line example file. It is now a crate, with one module for each part, so you can read one
at a time. The behaviour and the checks are the same as before. `src/lib.rs` keeps the original header: the framework,
the table of six analyses, and how we know it is right.

## Run it

From the `cookbook/` folder:

```sh
cargo run --release -p cb-dataflow-analysis-framework   # the report: the demo, the battery, the ladders
cargo test --release -p cb-dataflow-analysis-framework  # the same checks, one test each, plus unit tests
```

## Reading order

Read the files in this order. Each one uses only the files above it (unit tests aside).

| File | What it holds |
|---|---|
| `src/ir.rs` | The programs: four variables, instructions, terminators, blocks and the CFG. |
| `src/parser.rs` | A one-line-per-block text format for hand-written CFGs. |
| `src/framework.rs` | The `Analysis` trait, the worklist solver with FIFO, LIFO and reverse-postorder, and the fixpoint and monotonicity checks. |
| `src/analyses/mod.rs` | The list of analyses. |
| `src/analyses/reaching_defs.rs` | 1. Reaching definitions: forward, may. |
| `src/analyses/liveness.rs` | 2. Live variables: backward, may, with the switch for the injected bug. |
| `src/analyses/exprs.rs` | 3 and 4. Available and very busy expressions: forward and backward, must. |
| `src/analyses/const_prop.rs` | 5. Constant propagation over `Bot < C(k) < Top`. |
| `src/analyses/sign.rs` | 6. Sign analysis over sets of {neg, zero, pos}. |

The checks have their own folder.

| File | What it holds |
|---|---|
| `src/checks/mod.rs` | The list of checks and the seed. |
| `src/checks/demo.rs` | A hand-written CFG through every analysis, and three facts about it. |
| `src/checks/soundness.rs` | The concrete interpreter (the oracle) and one soundness check per analysis. |
| `src/checks/generate.rs` | Random CFGs, and the ladder CFG with nested back edges. |
| `src/checks/battery.rs` | 1,500 random CFGs through every check, the failure injection, and the ladder table. |
| `tests/checks.rs` | One test for each check, plus one that replays the report's seeded battery and pins its numbers. |
| `src/main.rs` | The binary: runs the checks in order and prints the report. |

Unit tests sit at the bottom of the module they test.

## Why the checks live in the library

The page tells readers to `cargo run` the recipe and read the report: the facts on the demo CFG, the battery's counts
and the tables of transfer evaluations by worklist order. So the binary has to run the checks, and the tests have to
run the same ones. Both can only reach the library, so `src/checks/` lives there. Each check returns the text it
reports, and `main` prints it.

The battery draws every random CFG, input and fact from one generator, in order. `tests/checks.rs` runs it with the
report's seed and checks the same numbers the binary prints.

## What is public

Only `checks`: the check functions, the generator `Rng` and its `SEED`. The IR, the framework and the
analyses are `pub(crate)` or private. `Analysis` is a `pub(crate)` trait, so you can add a seventh analysis inside
the crate without touching the public surface.
