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
| `ab` | the same comparison over many processes, each with a different memory layout, under a chosen class of core |

## Run it

```sh
cargo run --release -p cb-dbperf-workbench                      # about 40 seconds, four tables plus 3b
cargo run --release -p cb-dbperf-workbench -- ab 30             # layout-randomized A/B, 30 processes per version per class
cargo run --release -p cb-dbperf-workbench -- profile filter 3  # one operator in a loop, for a profiler or counters
cargo test --release -p cb-dbperf-workbench                     # 8 checks, under a second
```

## What one run showed

The x86 figures first; the Apple M4 Pro run follows them.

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

## On the MacBook Pro (Apple M4 Pro)

Apple M4 Pro (8 performance and 4 efficiency cores), 24 GB, macOS 27.0, rustc 1.98.1, Xcode's Instruments 27.2. Median of 3 runs of the program;
the machine was not quiet (another process held one core at 100%).

**Stages**, microseconds, 2,000,000 orders, 25% selectivity:

| Version | filter | join | aggregate | total |
|---|---|---|---|---|
| v0 rows + `std` maps | 6,233 | 6,159 | 2,654 | 14,954 |
| v1 columns + selection vector | 766 | 5,014 | 236 | 6,016 |
| v2 flat hash join | 3,384 | 1,213 | 235 | 4,873 |
| v3 fused loop | | | | 3,987 |

The notebook keeps all three steps: 2.48x, 1.25x, and **1.21x for the fused loop, which the x86 run reverted**. By selectivity, v2 and v3 take 0.86 and
0.87 ms at 1%, 4.85 and 3.96 at 25%, 8.82 and 7.49 at 50%, 6.62 and 3.85 at 99%. Note v2's filter: it went back to a branch (`if`) and costs 4.4
times v1's branch-free one, which hides part of what the flat table gains. `valgrind` is not available on macOS, so table 3 is skipped. Point
lookups: closed loop p50 125 ns and p99 543, open loop p99 959 ns and p99.9 25 us.

**Layout-randomized A/B** (`-- ab 30`), 1,000,000 orders, median of 30 processes, ms per query:

| Class (cpus seen) | v1 | v2 | v3 |
|---|---|---|---|
| user-interactive (performance, 4 to 11) | 3.38 | 2.42 | 2.02 |
| background (efficiency, 0 to 3) | 22.16 | 12.24 | 8.63 |

The verdicts hold under both (v1 to v2 1.39x and 1.81x, v2 to v3 1.20x and 1.42x). The same code is **4.3 to 6.6 times slower on the efficiency cores**,
and noisier (9 to 17% against 1%). The ratios between versions differ by core type, so a result has to say which core ran.

**Counters per operator** (Instruments "CPU Counters", recorded from the command line with `xctrace record --template "CPU Counters"`; its
modes are chosen with `--recording-options`). Each operator looped alone; median of 3 recordings, last 2.5 s of each. The four bottleneck figures
are Apple's shares of the core's sustainable instruction bandwidth; the two memory figures are shares of cycles from the "processing" mode.

| Operator | useful | processing | delivery | discarded | IPC | memory: waiting, nothing else to run | waiting, still executing | L1D load misses per run |
|---|---|---|---|---|---|---|---|---|
| filter (branchy, v2's) | 13 | 0 | 36 | **49** | 1.29 | 0.1 | 0.1 | 172,000 |
| join, `std` map probe | 37 | **56** | 0 | 7 | 3.66 | 1.3 | 45 | 1,083,000 |
| join, flat probe | 59 | 36 | 0 | 5 | 5.80 | 0.7 | 38 | 1,265,000 |
| aggregate | 58 | 31 | 0 | 10 | 5.26 | 0.3 | 0.1 | 55,000 |
| fused loop | 19 | 3 | 26 | **50** | 1.89 | **11.5** | 35 | 3,051,000 |

- **No operator is simply memory bound.** The joins have over a million L1D misses a run, but the out-of-order core keeps executing through almost
  all of them. Only the fused loop waits with nothing to do for a tenth of its cycles.
- **The filter and the fused loop lose half their bandwidth to wrong predictions.** That answers the question the x86 run left open about the fused
  loop: it is branch bound. It is still faster than three stages here.
- The `std` probe is processing bound with an IPC of 3.7 against 5.8 for the flat table: hashing is a chain of dependent instructions.
- A Time Profiler recording of the whole run (also from `xctrace`, no window needed) puts 37% of samples in `v3_fused`, 24% in the filter,
  12% in the flat probe and about 7% in SipHash, in line with the stage table.
- IPC is instructions over cycles from the raw fixed counters in the same trace. Which column of the export is which was settled with loops of known
  behaviour (a pointer chase, sorted and random branches), because the exported table does not name them.

## Not done

Hardware counters and a flame graph on Linux (no `perf` here), a `perf record` session, Windows, and link-order randomization in the A/B.
