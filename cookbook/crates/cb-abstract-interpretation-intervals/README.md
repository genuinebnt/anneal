# cb-abstract-interpretation-intervals

Abstract interpretation in miniature. A small language with overflow, division and array bounds checks is analysed
four times: with intervals, signs, parity, and the reduced product of intervals and parity. Loops converge thanks to
widening, and narrowing wins back the precision widening gave away. A zones (difference-bound matrix) sketch shows the
facts a relational domain keeps.

Every analysis is checked against the truth. Each abstract operation must contain every concrete result on random
sets. On 2000 random programs, every value a concrete run sees must lie inside what the analysis inferred, and every
run-time error must happen at a site that raised an alarm.

This was once a single 1,860-line example file. It is now a crate, with one module for each idea, so you can read
one at a time. The behaviour and the checks are the same as before. `src/lib.rs` keeps the original header: the
idea, why loops need widening, the machine model and the domains.

## Run it

From the `cookbook/` folder:

```sh
cargo run --release -p cb-abstract-interpretation-intervals   # the report: every check, with what it found
cargo test --release -p cb-abstract-interpretation-intervals  # the same checks, one test each, plus unit tests
```

## Reading order

Read the files in this order. Each one uses only the files above it.

| File | What it holds |
|---|---|
| `src/lang.rs` | The language: variables, operations with site ids, `if` and `while`, and the list of checks a program contains. |
| `src/concrete.rs` | The oracle: exact 32-bit runs that record every value and every run-time error. |
| `src/domains/mod.rs` | The `Dom` trait: what every abstract domain must provide. |
| `src/domains/interval.rs` | Intervals, with widening to thresholds. |
| `src/domains/sign.rs` | Signs: a set of negative, zero and positive. |
| `src/domains/parity.rs` | Parity: a set of even and odd. |
| `src/domains/product.rs` | The reduced product Interval x Parity. |
| `src/analyzer.rs` | The abstract interpreter: guards, loops to a fixpoint with widening and narrowing, alarms. |
| `src/dbm.rs` | Difference-bound matrices (zones), a relational domain, closed by Floyd-Warshall. |

The checks have their own folder. Most files there are one section of the report.

| File | What it holds |
|---|---|
| `src/checks/mod.rs` | The list of checks, the seed, and what the binary and the tests may call. |
| `src/checks/generate.rs` | The seeded generator, random programs and their concrete runs. |
| `src/checks/galois.rs` | Section 1: the Galois connection, local soundness of every operation, the fuel regression. |
| `src/checks/widening.rs` | Sections 2 and 3: the counting loop, and which domain proves which hand-written check. |
| `src/checks/zones.rs` | Section 4: what zones know that intervals forget; closure against brute force. |
| `src/checks/random.rs` | Section 5: soundness on 2000 random programs, and how many checks each domain proves. |
| `tests/checks.rs` | One test for each check, plus one that replays the report's seeded run. |
| `src/main.rs` | The binary: runs the checks in order and prints the report. |

Unit tests sit at the bottom of the module they test.

## Why the checks live in the library

The page tells readers to `cargo run` the recipe and read the report: the widening iterations, the table of proven
checks, the soundness counts. So the binary has to run the checks, and the tests have to run the same ones. Both can
only reach the library, so `src/checks/` lives there. Each check returns what it found instead of printing it, and
`main` prints.

The old file drew every random number from one generator, in order. The binary still does, so its numbers are the
same as before. The tests give each check a fresh generator, and one test replays the whole sequence.

## What is public

Only `checks`: the check functions, what they return (`TableRow`, `RandomReport`), the generator `Rng` and its
`SEED`. The language, the domains and the analyzer are `pub(crate)` or private. A reader who wants to analyse their
own program writes it in `src/checks/widening.rs`, next to the hand-written ones.
