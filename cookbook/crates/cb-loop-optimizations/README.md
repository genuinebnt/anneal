# cb-loop-optimizations

Loop optimisations on a small CFG IR. It finds loops with dominators, then moves invariant code out of them,
reduces multiplications to additions, unrolls by four and hoists bounds checks. Every pass is checked on 1500 random
programs: the result must match the original, and a trap must stay a trap. A third part works on affine loop nests:
dependence distances, the GCD test, and when interchange and fusion are legal.

This was once a single 1,880-line example file. It is now a crate, with one module for each pass, so you can read
one at a time. The behaviour and the checks are the same as before. `src/lib.rs` keeps the original header: the IR,
the cost model and what each pass may and may not do.

## Run it

From the `cookbook/` folder:

```sh
cargo run --release -p cb-loop-optimizations   # the report: every check, with what it found
cargo test --release -p cb-loop-optimizations  # the same checks, one test each, plus unit tests
```

## Reading order

Read the files in this order. Each one uses only the files above it.

| File | What it holds |
|---|---|
| `src/ir.rs` | The IR: registers, instructions, blocks and their costs. |
| `src/interp.rs` | The interpreter, the oracle: it runs a function, counts the cost and tells a trap from undefined behaviour. |
| `src/cfg.rs` | Part 1: dominators, back edges and natural loops. |
| `src/analysis.rs` | What the passes share: liveness, definitions in a loop, constants, preheaders. |
| `src/licm.rs` | Part 2: loop-invariant code motion, and when it is safe. |
| `src/strength.rs` | Strength reduction, and dead code elimination to clean up after it. |
| `src/unroll.rs` | Unrolling by four with a remainder loop. |
| `src/bounds.rs` | Bounds-check hoisting to one range check. |
| `src/front.rs` | A small structured language lowered to the IR: what the random programs are written in. |
| `src/nests.rs` | Part 3: affine loop nests, their evaluator, and an LRU cache simulator. |
| `src/dependence.rs` | Dependence distances, the GCD test, interchange and fusion legality. |

The checks have their own folder.

| File | What it holds |
|---|---|
| `src/checks/mod.rs` | The list of checks: what the binary and the tests may call. |
| `src/checks/generate.rs` | The seeded generator, random programs, inputs and nests. |
| `src/checks/dominators.rs` | Dominators against the textbook set definition. |
| `src/checks/demos.rs` | Three directed demos: LICM on `for` versus `do-while`, a conditional check, the whole pipeline on one loop. |
| `src/checks/passes.rs` | Every pass on 1500 random programs, with the table of savings. |
| `src/checks/nests.rs` | Part 3 against a concrete evaluator, and the cache misses interchange saves. |
| `tests/checks.rs` | One test for each check. |
| `src/main.rs` | The binary: runs the checks in order and prints the report. |

Unit tests sit at the bottom of the module they test.

## Why the checks live in the library

The page tells readers to `cargo run` the recipe and read the report: the table of rewrites and savings, the IR
dumps, the cache misses. So the binary has to run the checks, and the tests have to run the same ones. Both can only
reach the library, so `src/checks/` lives there. Each check returns the text it reports instead of printing it, and
`main` prints. Each check seeds its own generator, as the old file did, so its numbers never change.

## What is public

Only `checks`, the six check functions. The IR, the passes and the nests are `pub(crate)`. The IR types (`Func`,
`Block`, `Nest`, `Acc`, ...) are plain data, like a syntax tree: the passes rewrite their fields directly, so those
fields are `pub(crate)` too.
