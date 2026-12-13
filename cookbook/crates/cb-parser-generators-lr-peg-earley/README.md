# cb-parser-generators-lr-peg-earley

Three general parsing techniques, run on the same grammars: a packrat PEG, an SLR(1) table generator, and an Earley
parser. They fail in different ways. PEG never reports ambiguity, LR rejects grammars at generator time, and Earley
accepts anything context-free but leaves the ambiguity to you. Running all three side by side shows which is which.

This was once a single 1,500-line example file. It is now a crate, with one module for each engine, so you can read
one engine at a time. The behaviour and the checks are the same as before. `src/lib.rs` keeps the original header:
the grammar notation, how each engine works, why you need all three, and what to read next.

## Run it

From the `cookbook/` folder:

```sh
cargo run --release -p cb-parser-generators-lr-peg-earley   # every check, ending with the summary table
cargo test --release -p cb-parser-generators-lr-peg-earley  # the same checks, one test each, plus unit tests
```

## Reading order

Read the grammar module first. Then the engines in the header's order; each uses only `grammar`.

| File | Part |
|---|---|
| `src/grammar.rs` | The grammar notation, NULLABLE, FIRST and FOLLOW, and the parse tree every engine builds. |
| `src/peg.rs` | (a) PEG with packrat memoisation, left recursion detected, and the PEG grammars the checks use. |
| `src/lr.rs` | (b) LR(0) items, SLR(1) tables, conflict reports, yacc-style precedence, and the shift-reduce driver. |
| `src/earley.rs` | (c) The Earley chart, and counting or enumerating the parse trees over it. |

The checks have their own files.

| File | What it holds |
|---|---|
| `src/checks/mod.rs` | The list of checks and a seeded RNG. |
| `src/checks/corpus.rs` | The grammars, an oracle for each language, random sentences, the Catalan numbers. |
| `src/checks/lr.rs` | FIRST and FOLLOW, a table printed in full, precedence, and conflicts. |
| `src/checks/earley.rs` | Catalan tree counts, every tree of a short input, and how Earley's work grows. |
| `src/checks/peg.rs` | Packrat against backtracking, linear steps, left recursion, and a^n b^n c^n by lookahead. |
| `src/checks/agreement.rs` | All engines against the oracles on random strings, palindromes, and the summary table. |
| `tests/checks.rs` | One test for each check. |
| `tests/api.rs` | The public API, used the way a reader would use it. |
| `src/main.rs` | The demo binary. |

Unit tests sit at the bottom of the module they test.

## Why the checks live in the library

The page tells readers to `cargo run` the recipe and read the report: the tables, the tree counts, the step counts
and the summary. So the binary has to run the checks, and the tests have to run the same ones. Both can only reach
the library, so `src/checks/` lives there. The checks print their part of the report as before; `cargo test` hides
that output unless a test fails.

The old file did everything in one long `main`. Each section is now its own check. A section that needs a table an
earlier one built simply builds it again: the builders are deterministic, so the numbers are the same.

## What is public

- `Grammar::parse` writes a grammar; `Tree` is what the engines return (`show`, `shape`).
- `build_slr`, `Lr`, `Prec` and `Assoc` build an SLR(1) parser; `lr_parse` runs it.
- `earley`, `Chart` and `count_trees` run Earley and count trees.
- `peg_run`, `PegRun` and `PegGrammar`, with three of the PEG grammars (`peg_arith`, `peg_parens`, `peg_anbncn`).
- `checks`, for the binary and the tests.

Everything else is `pub(crate)` or private: items, item sets, the packrat memo table and the chart's items never
leave the crate.
