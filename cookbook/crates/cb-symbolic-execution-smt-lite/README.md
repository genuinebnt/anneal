# cb-symbolic-execution-smt-lite

Symbolic and concolic execution of a tiny imperative language, with a small SMT solver of its own. The program's
inputs become unknowns, every branch becomes a constraint, and the solver answers "can this assertion fail?". When
it can, the solver's model is an input that breaks it. When it cannot on any path, the assertion is proved (up to
the loop bound).

This was once a single 1,800-line example file. It is now a crate, with one module for each stage, so you can read one
stage at a time. The behaviour and the checks are the same as before. `src/lib.rs` keeps the original header: the
three engines, how the solver works, how it is verified and what to read next.

## Run it

From the `cookbook/` folder:

```sh
cargo run --release -p cb-symbolic-execution-smt-lite   # run every check and the three demos
cargo test --release -p cb-symbolic-execution-smt-lite  # the same checks, one test each, plus unit tests
```

## Reading order

Read the solver first, then the language, then the engines that use both. Each file uses only the files above it.

| File | Stage |
|---|---|
| `src/formula.rs` | Linear expressions over the unknowns, and formulas in negation normal form over atoms `lin <= 0`. |
| `src/theory.rs` | The theory solver: integer feasibility of a set of atoms in a box (bounds propagation, bisection). |
| `src/solver.rs` | DPLL(T): Tseitin encoding, the DPLL core, learnt theory lemmas. `solve_f` is the entry point. |
| `src/lang.rs` | The language (assign, `if`, `while`, `assume`, `assert`), its builders, and conditions as formulas. |
| `src/concrete.rs` | The concrete interpreter and the brute-force oracle every engine is compared with. |
| `src/symbolic.rs` | The symbolic engine: fork at every feasible branch, or merge states with fresh unknowns. |
| `src/concolic.rs` | The concolic driver: run concretely, negate one decision, solve, run again (generational search). |

The checks have their own files.

| File | What it holds |
|---|---|
| `src/checks/mod.rs` | The list of checks, a seeded RNG, and `replay`, which runs every counterexample concretely. |
| `src/checks/solver.rs` | Check (a): the solver against brute force on 3000 random formulas. |
| `src/checks/suite.rs` | Checks (b), (c), (e): 12 buggy and 6 safe hand-written programs, on all three engines. |
| `src/checks/random.rs` | Check (d): the same comparisons on 400 random programs. |
| `src/checks/demos.rs` | Path explosion, the concolic needle, and the loop bound. |
| `tests/checks.rs` | One test for each check and each demo. |
| `tests/api.rs` | The public API, used the way a reader would use it. |
| `src/main.rs` | The demo binary. |

Unit tests sit at the bottom of the module they test. The checks keep their old names (`test_suite`,
`demo_loop_bound`, ...), so the TRY NEXT exercises in the header still point at the right function.

## Why the checks live in the library

The page tells readers to `cargo run` the recipe and see the suite's table and every check's counts. So the binary
has to run the checks, and the tests have to run the same ones. Both can only reach the library, so `src/checks/`
lives there. Each check returns the lines it used to print, so a test can run it without the noise, and `main`
prints them.

## What is public

The public API is what you need to write a program and hunt its bugs:

- `Program`, `Stmt`, `Expr`, `Cond`, `Rel` and the builders (`prog`, `v`, `k`, `add`, `lt`, `iff`, `asg`, `assert_`,
  ...) write a program.
- `run_concrete`, `Res` and `brute_force_failures` run it concretely.
- `Engine` runs it symbolically (`new`, `run`, then `bugs` and `bound_hits`).
- `dart` and `Dart` run the concolic search.
- `checks`, for the binary and the tests.

Everything else is `pub(crate)` or private: formulas, the solver, the theory and the engine's states never leave
the crate.
