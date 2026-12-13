# cb-hindley-milner-inference

Hindley-Milner type inference for a small ML: ints, bools, lambdas, `let`, `let rec`, `if`, pairs and lists. It finds
the principal type of a program with no annotations at all. `let` generalises, so `let id = \x. x in (id 1, id true)`
is fine, while a lambda parameter keeps one type. Errors name the conflicting types and point at the exact fragment of
the source.

It uses the "levels" variant of Algorithm W, as OCaml does. Each type variable remembers how deep in `let`s it was
made, so generalising is one walk over the type, with no free-variable scan of the environment.

This was once a single 1,343-line example file. It is now a crate, with one module for each stage, so you can read one
at a time. The behaviour and the checks are the same as before. `src/lib.rs` keeps the original header: the idea,
levels, the occurs check, the language and how Rust differs.

## Run it

From the `cookbook/` folder:

```sh
cargo run --release -p cb-hindley-milner-inference   # the report: principal types, rejections, the fuzz
cargo test --release -p cb-hindley-milner-inference  # the same checks, one test each, plus unit tests
```

## Reading order

Read the files in this order. Each one uses only the files above it.

| File | What it holds |
|---|---|
| `src/types.rs` | Types and type schemes, and printing them with readable variable names. |
| `src/syntax.rs` | The syntax tree with source spans, the error type, and the lexer. |
| `src/parser.rs` | Recursive descent, one function per precedence level, and printing a tree back to source. |
| `src/infer.rs` | Unification with the occurs check, levels, generalisation and instantiation, `principal`. |
| `src/eval.rs` | An evaluator with fuel, and the test that a value has the shape its type promises. |

The checks have their own folder.

| File | What it holds |
|---|---|
| `src/checks/mod.rs` | The list of checks and the seed. |
| `src/checks/suites.rs` | Programs with their principal types, rejections with their spans, programs that run. |
| `src/checks/generate.rs` | The seeded generator and type-directed generation: a term built for a requested type. |
| `src/checks/fuzz.rs` | Generated terms are inferred, compared with the requested type and run; ill-typed ones are rejected. |
| `tests/checks.rs` | One test for each check, plus one that replays the report's seeded fuzz and pins its counts. |
| `src/main.rs` | The binary: runs the checks in order and prints the report. |

Unit tests sit at the bottom of the module they test.

## Why the checks live in the library

The page tells readers to `cargo run` the recipe and read the report: the table of principal types, the rendered
errors and the fuzz counts. So the binary has to run the checks, and the tests have to run the same ones. Both can
only reach the library, so `src/checks/` lives there. Each check returns the text it reports, and `main` prints it.

The fuzz draws every random term from one generator, in order. `tests/checks.rs` runs it with the report's seed and
checks the same numbers the binary prints.

## What is public

Only `checks`: the check functions, the generator `Rng` and its `SEED`. Types, the parser, inference and the
evaluator are `pub(crate)` or private, so you are free to change them.
