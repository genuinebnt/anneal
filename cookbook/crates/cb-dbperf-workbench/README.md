# cb-dbperf-workbench

The performance loop on a database query: measure, find the stage, change one thing, re-measure, decide with a rank test, write the
line in the notebook. It is the first crate of the database performance chapter ([plan](../../../docs/cookbook/DB_PERF_PLAN.md)) and
the template the rest follow. It builds on [cb-perf-measure](../cb-perf-measure/README.md).

The query (join, filter, group by) is written four times, each checked against an oracle on edge ranges:

| Module | What |
|---|---|
| `data` | seeded tables: 64-byte row structs and the same data as columns; skewed customer key; 1 in 100 orders is an orphan |
| `query` | the oracle and four versions: rows with `std` maps; columns and a selection vector; a flat hash join; a fused loop |
| `notebook` | before and after samples, a verdict from a rank test and a minimum effect |
| `counts` | instruction counts from `valgrind --tool=cachegrind` (skipped when valgrind is missing) |
| `lookup` | point lookups on a sorted array as a latency histogram, closed loop against open loop |

## Run it

```sh
cargo run --release -p cb-dbperf-workbench     # about 40 seconds, four tables plus 3b
cargo test --release -p cb-dbperf-workbench    # 7 checks, under a second
```

## What one run showed

4 vCPU x86-64 cloud VM, no hardware counters, 2,000,000 orders, 100,000 customers, one query at 25 percent selectivity.
Timings move 20 to 50 percent between runs on this VM (the v1 to v2 step read 1.55x in one run and 1.17x in another), so read the
direction and the order of magnitude, not the second digit.

| Version | Total (ms) | Instructions (100,000 orders) |
|---|---|---|
| v0 rows + `std` maps | 30 to 37 | 13.1 M |
| v1 columns + selection vector | 11 to 13 | 9.9 M |
| v2 flat hash join | 8 to 9 | 2.9 M |
| v3 fused loop | 11 to 18 (slower than v2 at 1 and 25 percent selectivity, faster at 50 and 99) | 2.1 M |

- The biggest single step is the layout: reading the 4-byte `day` column instead of a 64-byte row (2.9x, repeatable).
- The flat table beats `std::HashMap` by 1.2 to 1.6x here. Instruction count falls 3.4x, time much less: the join is memory bound.
- **The honest negative:** fusing the loop cut instructions by 30 percent and made the query slower at 25 percent selectivity. Timing
  alone does not say why; the likely cause is the filter branch mispredicting around the dependent hash probes, but no branch-miss
  counter ran here. Run it on the M4 (see [DB_PERF_M4](../../../docs/cookbook/DB_PERF_M4.md)) before believing it.
- Instruction counts and time disagree in direction for v3. That is the reason `counts` is a guard and not a ranking.
- Point lookups on a 4M-key sorted array: closed loop p99 about 1 microsecond, open loop at one lookup per 2 microseconds p99 10 to 15
  microseconds. The closed loop hides the queue.

## Reading order

`data.rs`, `query.rs` (v0 to v3), `notebook.rs`, then `main.rs` for the tables.

## Not done

Hardware counters and a flame graph (no `perf` here), a `perf record` session, Windows, AArch64 timings (waiting for the M4), and the
top-down column per operator, which needs counters.
