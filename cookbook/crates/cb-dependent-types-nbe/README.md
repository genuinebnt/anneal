# cb-dependent-types-nbe

A tiny dependent type theory, small enough to read in an afternoon. Types and terms share one syntax, so a type can
compute: `Vec Nat (plus 2 3)` and `Vec Nat 5` are the same type. The kernel checks proofs written as terms, such as
the commutativity of `plus` by induction.

Two ideas carry it. Normalisation by evaluation compares types by evaluating them into values and comparing those,
not by substituting into terms. Bidirectional elaboration lets a lambda drop its annotation when the expected type is
known, and solves holes `_` by unification. A typed hole `?name` reports its goal and its context.

The checks run the kernel on 18 definitions and proofs and on 20 wrong programs. They test NbE against a naive
normaliser by substitution on 1,000 random terms, and test conversion for symmetry, transitivity and eta.

This was once a single 1,480-line example file. It is now a crate, with one module for each stage, so you can read
one at a time. The behaviour and the checks are the same as before. `src/lib.rs` keeps the original header: the
theory, why NbE, conversion, elaboration with holes, and how Rust differs.

## Run it

From the `cookbook/` folder:

```sh
cargo run --release -p cb-dependent-types-nbe   # the report: proofs, wrong programs, holes, differential tests
cargo test --release -p cb-dependent-types-nbe  # the same checks, one test each, plus unit tests
```

## Reading order

Read the files in this order. Each one uses only the files above it.

| File | What it holds |
|---|---|
| `src/core.rs` | Terms with de Bruijn indices, the primitives and their types as source text, and the printer. |
| `src/nbe.rs` | Values with de Bruijn levels, `eval`, the computation rules, `quote`, and the store of holes. |
| `src/parser.rs` | The surface syntax: telescopes, arrows, `let`, annotations, numerals and holes. |
| `src/unify.rs` | Definitional equality with eta, solving a hole after a scope and occurs check, and `zonk`. |
| `src/elab.rs` | `check` and `infer`, the typing context, and a `Program` of definitions that later ones compute through. |

The checks have their own folder.

| File | What it holds |
|---|---|
| `src/checks/mod.rs` | The list of checks, the seed, and the big stack they run on. |
| `src/checks/naive.rs` | The oracle: normalisation by repeated substitution, and eta contraction. |
| `src/checks/generate.rs` | The seeded generator and random System T terms, with convertible rewrites. |
| `src/checks/programs.rs` | The definitions and proofs, the wrong programs, and the hole cases. |
| `src/checks/differential.rs` | NbE against the oracle, and conversion against beta-eta normal forms. |
| `tests/checks.rs` | One test for each check, plus one that replays the report's seeded run. |
| `src/main.rs` | The binary: runs the checks in order and prints the report. |

Unit tests sit at the bottom of the module they test.

## Why the checks live in the library

The page tells readers to `cargo run` the recipe and read the report: the normal forms of the examples, the
rejection messages and the counts of the random tests. So the binary has to run the checks, and the tests have to run
the same ones. Both can only reach the library, so `src/checks/` lives there. Each check returns the text it reports,
and `main` prints it.

The old file ran everything on a thread with a 128 MiB stack, and drew both differential tests from one generator.
The binary still does both. `on_check_stack` runs a check on such a thread and raises a panic again, so a failed check
fails its test. The store of holes is per thread, so every test starts with an empty one.

## What is public

Only `checks`: the check functions, the generator `Rng` and its `SEED`, and `CHECK_STACK` with `on_check_stack`.
Terms, values, the parser, unification and elaboration are `pub(crate)` or private.
