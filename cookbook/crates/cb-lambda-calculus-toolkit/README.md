# cb-lambda-calculus-toolkit

The untyped lambda calculus has one computation rule, beta: `(\x. b) a -> b[x := a]`. Numbers, booleans, data and
recursion are all encodings on top of it. This crate builds the machinery around that one rule and checks each piece
against another.

Named terms get capture-avoiding substitution and alpha-equivalence. De Bruijn terms make alpha-equivalent terms
equal, and their reducer must take exactly the same steps as the named one. Four reduction strategies, a random-redex
strategy and a call-by-need machine must all agree on normal forms (Church-Rosser). Church and Scott encodings must
compute like integers. Bracket abstraction turns terms into S, K, I, B and C combinators, and back, without changing
their normal form.

This was once a single 1,415-line example file. It is now a crate with one module per layer, so you can read one at a
time. The behaviour and the checks are the same as before. `src/lib.rs` keeps the original header: the five parts,
why fuel stands in for a halting check, and how Rust closures differ.

## Run it

From the `cookbook/` folder:

```sh
cargo run --release -p cb-lambda-calculus-toolkit   # the report: every check, with what it found
cargo test --release -p cb-lambda-calculus-toolkit  # the same checks, one test each, plus unit tests
```

## Reading order

Read the files in this order. Each one uses only the files above it.

| File | What it holds |
|---|---|
| `src/named.rs` | Named terms, printing, free variables, capture-avoiding substitution, alpha-equivalence. |
| `src/parser.rs` | Text to named terms: `\x y. t`, application, parentheses. |
| `src/debruijn.rs` | Nameless terms: conversion both ways, `shift`, substitution and beta. |
| `src/random.rs` | The seeded generator and random closed terms. |
| `src/reduce.rs` | Normal, applicative, by-name and by-value order; the de Bruijn reducer; random redexes. |
| `src/machine.rs` | A Krivine machine, by name and by need, and reading its closures back as terms. |
| `src/encodings.rs` | Church and Scott data, Y and Z, and decoders back to integers and booleans. |
| `src/combinators.rs` | Bracket abstraction (naive, with B and C, with eta) and combinator reduction. |

The checks have their own folder.

| File | What it holds |
|---|---|
| `src/checks/mod.rs` | The list of checks, the seed, and the big stack they run on. |
| `src/checks/syntax.rs` | Substitution, alpha and de Bruijn; the parser round trip. |
| `src/checks/evaluation.rs` | The strategy table, named vs de Bruijn, Church-Rosser, the machines. |
| `src/checks/data.rs` | Encodings against integers; Y and Z under call-by-value. |
| `src/checks/ski.rs` | Combinator sizes, arithmetic through combinators, the round trip. |
| `tests/checks.rs` | One test for each check, plus one that replays the report's seeded run. |
| `src/main.rs` | The binary: runs the checks in order and prints the report. |

Unit tests sit at the bottom of the module they test.

## Why the checks live in the library

The page tells readers to `cargo run` the recipe and read the report: the strategy table, the combinator sizes and
the counts of each random test. So the binary has to run the checks, and the tests have to run the same ones. Both
can only reach the library, so `src/checks/` lives there. Each check returns the text it reports, and `main` prints
it.

The old file drew every random term from one generator, in order, on a thread with a 256 MiB stack. The binary still
does both. `on_check_stack` runs a check on such a thread and re-raises a panic, so a failed check fails its test.

## What is public

Only `checks`: the check functions, the generator `Rng` and its `SEED`, and `CHECK_STACK` with `on_check_stack`.
Terms, the parser, the reducers, the machine and the combinators are `pub(crate)` or private.
