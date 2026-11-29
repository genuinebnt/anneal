# cb-egraph-equality-saturation

E-graphs and equality saturation, in the style of the `egg` library. An e-graph holds many equal versions of a term at
once, so an optimiser never has to pick a rewrite order. You add a term, let the rules fill the e-graph with every
version they can prove equal, and then extract the cheapest one.

This was once a single 1,500-line example file. It is now a crate, with one module for each stage, so you can read one
stage at a time. The behaviour and the checks are the same as before. `src/lib.rs` keeps the original header: the
problem, the terms (e-node, e-class, congruence, e-matching, analysis, extraction), how it is verified and what to
read next.

## Run it

From the `cookbook/` folder:

```sh
cargo run --release -p cb-egraph-equality-saturation   # run every check and the four demos
cargo test --release -p cb-egraph-equality-saturation  # the same checks, one test each, plus unit tests
```

## Reading order

The stages run in this order, and that is the best order to read them in. Each file uses only the files above it.

| File | Stage |
|---|---|
| `src/lang.rs` | The terms: four operators, variables and constants, wrapping arithmetic, printing and parsing s-expressions. |
| `src/rules.rs` | Patterns with `?a` variables, and the sixteen rewrite rules. |
| `src/egraph.rs` | The e-graph itself: hash-consing, union-find, constant folding as an analysis, and the deferred `rebuild`. |
| `src/ematch.rs` | E-matching: where does a pattern match? And `instantiate`, which adds a rule's right-hand side. |
| `src/saturate.rs` | The saturation loop: search, apply, rebuild, with a backoff scheduler and budgets. |
| `src/extract.rs` | Tree extraction (a bottom-up dynamic program), and `optimise`, the whole pipeline. |
| `src/dag.rs` | DAG extraction, where a shared sub-term is paid for once: greedy, and exhaustive for small e-graphs. |

The checks have their own files.

| File | What it holds |
|---|---|
| `src/checks/mod.rs` | The list of checks, a seeded RNG and a random-term generator. |
| `src/checks/soundness.rs` | Checks 1 and 2: the rules are sound, and `rebuild` agrees with brute-force congruence closure. |
| `src/checks/extraction.rs` | Check 3: both extractors against an oracle. |
| `src/checks/saturation.rs` | Checks 4 and 5: rule order does not matter, and 2000 random terms keep their meaning. |
| `src/checks/demos.rs` | The four demos: identities, factoring, Horner's rule, the AC explosion. |
| `tests/checks.rs` | One test for each check and each demo. |
| `tests/api.rs` | The public API, used the way a reader would use it. |
| `src/main.rs` | The demo binary. |

Unit tests sit at the bottom of the module they test. The checks keep their old names (`test_dag_extraction`,
`demo_explosion`, ...), so the TRY NEXT exercises in the header still point at the right function.

## Why the checks live in the library

The page tells readers to `cargo run` the recipe and see every check pass, with its counts. So the binary has to run
the checks, and the tests have to run the same ones. Both can only reach the library, so `src/checks/` lives there.
Each check returns the lines it used to print, so a test can run it without the noise, and `main` prints them.

## What is public

The public API is what you need to optimise a term:

- `parse_term`, `Term` and `Op` write a term and evaluate it.
- `full_rules`, `finite_rules` and `Rewrite` are the rules.
- `EGraph` and `Id` hold the e-graph. `add_term`, `merge`, `rebuild`, `find` and `num_nodes` are its public methods.
- `run`, `Limits`, `Report` and `Stop` saturate it. `Limits` is a plain settings struct, so its fields are public.
- `extract`, `optimise`, `term_cost`, `cost_size` and `cost_weighted` read the best term back.
- `checks`, for the binary and the tests.

Everything else is `pub(crate)` or private: e-nodes, classes, patterns, e-matching and the DAG extractors never leave
the crate.
