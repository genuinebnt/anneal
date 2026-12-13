# cb-asof-joins-gap-filling

Time series rarely share timestamps, so an ordinary equi-join finds nothing. This crate joins them anyway. It has the
ASOF join (each row meets the latest, next or nearest row of the other side), window and interval joins, resampling
onto a grid with five fill rules, and the integer time math that local days need.

Every fast version has a brute-force oracle next to it. The checks run both on thousands of seeded random cases and
demand the same answer.

This was once a single 1,150-line example file. It is now a crate with one module per idea, so you can read one join
at a time. The behaviour and the checks are the same as before. `src/lib.rs` keeps the original header: the exact
semantics of direction, tolerance and ties, and what to read next.

## Run it

From the `cookbook/` folder:

```sh
cargo run --release -p cb-asof-joins-gap-filling   # every check, with the trades/quotes and tolerance tables
cargo test --release -p cb-asof-joins-gap-filling  # the same checks, one test each, plus unit tests
```

## Reading order

| File | Stage |
|---|---|
| `src/events.rs` | One event, and the order and duplicate policies that turn raw input into a clean series. |
| `src/asof.rs` | The ASOF join: runs of equal timestamps, one shared `choose`, a merge join, a binary-search join and the oracle. |
| `src/window.rs` | The window join (sliding pointers) and the interval join (a sweep with an active set per side). |
| `src/resample.rs` | Bucket means on a regular grid, then a fill rule for the empty buckets. |
| `src/civil_time.rs` | Days to y/m/d and back, a US-style DST rule, and local-to-UTC with gaps and folds. |

The checks have their own folder.

| File | What it holds |
|---|---|
| `src/checks/mod.rs` | The list of checks and the seed the binary starts from. |
| `src/checks/random.rs` | The seeded generator and random event streams. |
| `src/checks/joins.rs` | The joins against their oracles, and the trades/quotes example. |
| `src/checks/resample.rs` | Every fill rule against the oracle. |
| `src/checks/policies.rs` | The order and duplicate policies, and match rate against tolerance. |
| `src/checks/time_zones.rs` | Civil-date round trips, DST gaps and folds, and 23- and 25-hour local days. |
| `tests/checks.rs` | One test for each check. |
| `src/main.rs` | The demo binary. |

Unit tests sit at the bottom of the module they test.

The stage modules do not depend on each other, except that the joins use the event type from `events.rs`. So you can
start with any of them.

## Why the checks live in the library

The page tells readers to `cargo run` the recipe and see every check pass. So the binary has to run the checks, and
the tests have to run the same ones. Both can only reach the library, so `src/checks/` lives there. The binary runs the
checks in a row on one generator, as the old file did, so its output is the same. Each test starts from the seed on
its own.

## What is public

Every stage is `pub(crate)`: visible to the checks, not to the outside world. The public API is `checks`: one function
per check, the generator `Rng` and the `SEED` the binary uses.
