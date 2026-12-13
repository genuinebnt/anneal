# cb-cps-closure-conversion-lambda-lifting

The middle end of a compiler for a language with first-class functions, one stage at a time. A small strict language
goes through uniquify, A-normal form, CPS (Plotkin's and the one-pass transform), closure conversion, lambda lifting
and defunctionalisation. Each stage has its own machine, so the program's meaning is checked again after every step.
A trampoline shows what tail calls save.

This was once a single 2,030-line example file. It is now a crate, with one module for each stage, so you can read
one at a time. The behaviour and the checks are the same as before. `src/lib.rs` keeps the original header: the
pipeline, why each stage exists and its limits.

## Run it

From the `cookbook/` folder:

```sh
cargo run --release -p cb-cps-closure-conversion-lambda-lifting   # the report: the demos, then the random checks
cargo test --release -p cb-cps-closure-conversion-lambda-lifting  # the same demos and checks, one test each, plus unit tests
```

## Reading order

The stages run in this order, and that is the best order to read them in. Each file uses only the files above it.

| File | Stage |
|---|---|
| `src/lang.rs` | The language: terms, builders, size and a printer. |
| `src/parser.rs` | An s-expression reader, so programs can be written as text. |
| `src/names.rs` | Free variables, and 0. uniquify: every binder gets its own name. |
| `src/eval.rs` | The reference interpreter, and the trampoline for tail calls. |
| `src/anf.rs` | 1. A-normal form. |
| `src/cps.rs` | 2. CPS: Plotkin's transform, the one-pass transform, and a machine without a stack. |
| `src/closure.rs` | 3. Closure conversion to closed code and flat records, and its machine. |
| `src/lift.rs` | 4. Lambda lifting to supercombinators, and its machine. |
| `src/defun.rs` | 5. Defunctionalised CPS: continuations as data, saved to text and resumed. |

The checks have their own folder.

| File | What it holds |
|---|---|
| `src/checks/mod.rs` | The list of checks, the seed, and the big stack they run on. |
| `src/checks/generate.rs` | The seeded generator and random typed programs. |
| `src/checks/demos.rs` | The four demos: every stage on one program, hygiene, tail calls, a saved computation. |
| `src/checks/random.rs` | Every stage on 1500 random programs, and free variables against an oracle. |
| `tests/checks.rs` | One test for each demo and check, plus one that replays the report's seeded run. |
| `src/main.rs` | The binary: runs everything in order and prints the report. |

Unit tests sit at the bottom of the module they test.

## Why the checks live in the library

The page tells readers to `cargo run` the recipe and read the report: the program after each stage, the recursion
depths, the saved state and the code growth of each stage. So the binary has to run the checks, and the tests have to
run the same ones. Both can only reach the library, so `src/checks/` lives there. Each check returns the text it
reports, and `main` prints it.

The machines keep `Rc` environments, and freeing a long continuation chain recurses inside `Drop`. So the old file
ran on a thread with a 512 MiB stack, and the binary still does. `on_check_stack` runs a check on such a thread and
re-raises a panic, so a failed check fails its test.

## What is public

Only `checks`: the demos and checks, the generator `Rng` and its `SEED`, and `CHECK_STACK` with `on_check_stack`.
Every stage and every machine is `pub(crate)` or private.
