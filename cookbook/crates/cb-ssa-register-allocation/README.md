# cb-ssa-register-allocation

A mini compiler back end. A small structured program goes in. It is lowered to a control-flow graph, turned into SSA,
optimised, taken out of SSA again, given registers for a machine with K of them, and run on a tiny emulator. Every
stage is checked by running its output, not by reading it.

This was once a single 2,300-line example file. It is now a crate, with one module for each stage, so you can read one
stage at a time. The behaviour and the checks are the same as before. `src/lib.rs` keeps the original header: the
pipeline, why SSA, why this dominator algorithm, the two out-of-SSA bugs and what to read next.

## Run it

From the `cookbook/` folder:

```sh
cargo run --release -p cb-ssa-register-allocation   # show one program after every stage, then run every check
cargo test --release -p cb-ssa-register-allocation  # the same checks, one test each, plus unit tests
```

## Reading order

The stages run in this order, and that is the best order to read them in.

| File | Stage |
|---|---|
| `src/ir.rs` | The IR: three-address instructions in basic blocks, with phis, and how it prints. |
| `src/source.rs` | The source language, its reference evaluator, and the lowering to a CFG. |
| `src/interp.rs` | The IR interpreter. Every check runs a stage's output through it. |
| `src/dom.rs` | Reverse postorder, dominators (Cooper-Harvey-Kennedy), dominance frontiers, loop depths. |
| `src/ssa.rs` | SSA construction: phis at the iterated dominance frontier, renaming down the dominator tree. |
| `src/opt.rs` | Constant and copy propagation, folding, branch folding, unreachable blocks, dead code. |
| `src/out_of_ssa.rs` | Phis to copies: split critical edges, sequentialise parallel copies. |
| `src/liveness.rs` | Liveness to a fixpoint over bit sets, and the interference graph. |
| `src/regalloc.rs` | Graph colouring and linear scan, both with spill-and-retry. |
| `src/machine.rs` | Code for a K-register machine, and the emulator that runs it. |

The demo and the checks have their own files.

| File | What it holds |
|---|---|
| `src/demo.rs` | One small loop, printed after every stage. The binary shows it first. |
| `src/corpus/generator.rs` | A seeded generator of random structured programs that always terminate. |
| `src/checks/pipeline.rs` | One function through every stage, each stage run on the same inputs. |
| `src/checks/pitfalls.rs` | The sequentialiser, and the swap and lost-copy problems. |
| `src/checks/random.rs` | 300 random programs through the pipeline, with totals. |
| `tests/checks.rs` | One test for each check. |
| `tests/api.rs` | The demo and the checks, used from outside. |
| `src/main.rs` | The demo binary. |

Unit tests sit at the bottom of the module they test. Most of them share one small program, `sum_to`, from the tests
in `source.rs`.

The modules form a chain: each stage uses only the stages before it.

## Why the checks live in the library

The page tells readers to `cargo run` the recipe and see every check pass, with a table of spills and code size for
each K and each allocator. So the binary has to run the checks, and the tests have to run the same ones. Both can
only reach the library, so `src/checks/` lives there and both call it. Each check returns what it counted, and the
binary prints it.

`src/demo.rs` is outside `src/checks/`, but the binary needs it, so `Cargo.toml` names it in `study_keep`. Then
`./study.sh --blank` leaves it whole.

## What is public

Every stage is `pub(crate)`. A stage is visible to the other stages, but not to the outside world. The IR types stay
private, so nothing outside can build a broken function. The public API is only what the binary and the tests need:

- `demo::demo` returns the text the binary prints first.
- `checks` has the three checks, and the counts they return: `Pitfalls`, `Summary`, `Report`, and inside the report
  `OptStats` and `LowerStats`.
