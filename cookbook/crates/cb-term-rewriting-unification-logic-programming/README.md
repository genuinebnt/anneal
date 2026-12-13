# cb-term-rewriting-unification-logic-programming

Five ways to solve equations between terms. Three unification algorithms, term rewriting with Knuth-Bendix
completion, a Prolog engine, miniKanren and Datalog. They all share one term type, and each is checked against an
oracle: brute force, a concrete group, or Floyd-Warshall.

This was once a single 2,400-line example file. It is now a crate, with one module for each section, so you can read
one section at a time. The behaviour and the checks are the same as before. `src/lib.rs` keeps the original header:
what is in each section, what to read, and the exercises under TRY NEXT.

## Run it

From the `cookbook/` folder:

```sh
cargo run --release -p cb-term-rewriting-unification-logic-programming   # run every section's checks and print them
cargo test --release -p cb-term-rewriting-unification-logic-programming  # the same checks, one test each, plus unit tests
```

## Reading order

Read the shared data type first, then the sections in order. Each section uses only the ones before it.

| File | What it holds |
|---|---|
| `src/terms.rs` | The term type (`V` for a variable, `F` for a symbol with arguments), builders and printing. |
| `src/parser.rs` | A Prolog-style reader for terms, clauses, queries and rules. |
| `src/unify.rs` | 1. Robinson, Martelli-Montanari and union-find unification, all with the occurs check. |
| `src/rewrite.rs` | 2. Matching, normal forms, the path order LPO, critical pairs and Knuth-Bendix completion. |
| `src/prolog.rs` | 3. SLD resolution with backtracking, cut, negation as failure and arithmetic. |
| `src/kanren.rs` | 4. microKanren: goals as streams with fair interleaving, and relations that run backwards. |
| `src/datalog.rs` | 5. Bottom-up evaluation, naive and semi-naive. |

The checks have their own files, one for each section.

| File | What it checks |
|---|---|
| `src/checks/mod.rs` | The seeded generator, and one entry point per section that the binary and the tests call. |
| `src/checks/unification.rs` | The three unifiers agree, and the answer is most general. The exponential family. |
| `src/checks/rewriting.rs` | Completion of the group axioms, checked in the group S3. |
| `src/checks/prolog.rs` | The engine against Rust oracles on 500 random programs. |
| `src/checks/kanren.rs` | `appendo` against Prolog, factoring by running `mulo` backwards, synthesis. |
| `src/checks/datalog.rs` | Naive and semi-naive against Floyd-Warshall, and the cycle SLD cannot finish. |
| `tests/checks.rs` | One test for each section. |
| `tests/api.rs` | The sections in the binary's order, and the big-stack helper. |
| `src/main.rs` | The demo binary. |

Unit tests sit at the bottom of the module they test.

## Why the checks live in the library

The page tells readers to `cargo run` the recipe and see every check pass, with its counts. So the binary has to run
the checks, and the tests have to run the same ones. Both can only reach the library, so `src/checks/` lives there
and both call it. Each section returns the lines it reports, and the binary prints them under the section's title.

The binary draws all its random numbers from one generator, section after section. So the counts it prints depend
on the order the sections run in. The tests start each section from its own seed instead.

The SLD engine and the unifiers recurse deeply, so the checks run on a thread with a 512 MB stack (`on_big_stack`).
That memory is reserved, not used up front.

## What is public

Every section is `pub(crate)`. A section is visible to the later ones, but not to the outside world. The public API
is what the binary and the tests need:

- `checks::unification`, `rewriting`, `prolog`, `kanren` and `datalog` run one section's checks and return its
  report.
- `checks::Rng` is the seeded generator they draw from.
- `on_big_stack` and `CHECK_STACK` give a check the stack it needs.
