# cb-dbperf-capstone

The whole performance loop on one query. Crate 14, the last, of the [database performance chapter](../../../docs/cookbook/DB_PERF_PLAN.md).

The query is the one from `cb-dbperf-workbench`: filter orders by day, join to customers for the region, group by region and sum `qty * price`.
This crate starts from the workbench versions v0 to v3 and adds three engine steps, then keeps or reverts every change with the workbench notebook (a rank test and a 5 percent minimum effect), and finally rebuilds the best version under different compiler settings.

| Step | Change | Where the idea came from |
|---|---|---|
| E3 | customer ids are bounded, so a direct array replaces the hash join (one load; falls back to the flat table when ids are sparse) | node-layout and join-aggregate: the cheapest probe is no probe |
| E4b | one fused pass over the direct array, with `if` on the filter and the join (an ablation, to test the workbench's slow fused loop) | workbench |
| E4 | one pass with no branch on the data: the filter result (0 or 1) is multiplied in and orphans land in a sink slot | vectorized-engine |
| E5 | E4 on N threads, morsels of 65,536 rows from one atomic counter, per-thread accumulators merged | latches-timestamps, numa-placement |

Checks (`tests/oracle.rs`, 3): E3, E4, E4b and E5 equal the oracle on 8 day ranges (empty, inverted, the whole range, the last day, past the end), with 1, 2, 3 and 8 threads and morsels of 1, 7, 4,096 and 1,000,000 rows;
empty and tiny inputs (0 orders, 0 customers, 1 of each); the direct array is used for dense ids and not for ids up to 2^32 (no 4 GiB allocation), a sparse-id table takes the hash path and still equals the oracle, and an id past the end of the array is an orphan, not a panic.

## Run it

```sh
cargo run --release -p cb-dbperf-capstone              # about 20 seconds
cargo run --release -p cb-dbperf-capstone -- matrix    # one line, for the build-flag table
cargo test --release -p cb-dbperf-capstone             # 3 checks
```

## What one run showed

The x86 tables first; the Apple M4 Pro run and a side-by-side table follow them.

2,000,000 orders, 100,000 customers, 4 vCPU x86-64 VM, median of 21 samples, noise under 2 percent except the threaded row.

| Version | ns per order row | vs v0 |
|---|---|---|
| v0 rows and std maps | 20.4 | 1.0x |
| v1 columns + selection vector | 7.7 | 2.6x |
| v2 flat hash join | 5.3 | 3.8x |
| v3 fused loop with branches | 10.1 | 2.0x (reverted) |
| E3 direct-array join | 3.36 | 6.1x |
| E4b one pass, with branches | 3.03 | 6.7x |
| E4 one predicated pass | 1.59 | 12.8x |
| E5 four threads | 0.61 | 33.5x |

| E5 threads | 1 | 2 | 4 | 8 (on 4 vCPUs) |
|---|---|---|---|---|
| ns per row | 1.86 | 1.07 | 0.69 | 0.75 |
| speedup | 1.00x | 1.74x | 2.71x | 2.49x |

| Build of E3 / E4 / E5 (ns per row, three runs each) | E3 | E4 | E5 |
|---|---|---|---|
| default release | 2.99 to 3.37 | 1.58 to 1.64 | 0.59 to 0.61 |
| fat LTO, one codegen unit | 3.09 to 3.21 | 1.54 to 1.57 | 0.55 to 0.59 |
| LTO + `target-cpu=x86-64-v3` | 3.02 to 3.11 | 1.51 to 1.53 | 0.56 to 0.62 |
| LTO + `target-cpu=native` (AVX-512 here) | 3.08 to 3.43 | 1.56 to 1.61 | 0.56 to 0.58 |
| LTO + profile-guided optimization | 3.32 to 3.62 | 1.54 to 1.63 | 0.52 to 0.68 |

- Each of the six kept changes was worth 1.4 to 2.7 times, and together they took the query from 20.4 to 0.61 ns per row (33 times). The biggest single steps were columns (2.6x), four threads (2.6x on 4 cores, 2.7x at best) and the predicated pass (1.9x).
- **The workbench's open question is answered only in part.** Crate 0 left the fused loop slower than the staged one with a guess that branch misses were the cause. The ablation says the guess was not the whole story: a fused pass with branches over a direct array (E4b, 3.03) was not slow, it was a little faster than the staged version (3.36). The fused loop of v3 lost for another reason, most likely the hash probe's data-dependent loop inside a branchy body, which was not measured. What the ablation does show is that removing the filter branch is worth 1.9 times (3.03 to 1.59), consistent with about a quarter of days passing the filter in random order.
- **Compiler settings did nothing measurable.** Fat LTO, a CPU target and PGO each moved the result by less than the 3 to 10 percent run-to-run spread, and the PGO build of E3 was a little slower (3.3 to 3.6 against about 3.1). That is plausible: the hot loops are small and straight, the code is already in one crate, and there is little for inlining or layout to fix. A larger engine with a big branchy call tree is where PGO pays, and none was measured here.
- Threads gave 2.7 times on 4 cores and nothing beyond that (8 threads on 4 vCPUs: 2.5x). Part of the shortfall is memory bandwidth: the pass streams 16 bytes per row from four columns; it was not measured.
- The direct array is a property of this data (ids up to 300,011 for 100,000 customers). It is guarded by a density test and a fallback, and the fallback is tested, because an array indexed by a sparse 32-bit id is the kind of shortcut that is right on the demo and wrong on the next table.

## x86-64 against AArch64

The same ladder on a MacBook Pro (Apple M4 Pro, 8 performance and 4 efficiency cores, 24 GB, macOS 27.0, rustc 1.98.1). Median of 3 runs of the
program; the machine was not quiet (another process held one core at 100%). ns per order row.

| Version | x86 VM | vs v0 | M4 Pro | vs v0 |
|---|---|---|---|---|
| v0 rows and `std` maps | 20.4 | 1.0x | 7.37 | 1.0x |
| v1 columns + selection vector | 7.7 | 2.6x | 2.95 | 2.5x |
| v2 flat hash join | 5.3 | 3.8x | 2.40 | 3.1x |
| v3 fused loop with branches | 10.1 | 2.0x (reverted) | 1.98 | 3.7x (kept) |
| E3 direct-array join | 3.36 | 6.1x | 2.13 | 3.5x |
| E4b one pass, with branches | 3.03 | 6.7x | 1.87 | 3.9x |
| E4 one predicated pass | 1.59 | 12.8x | 1.44 | 5.1x |
| E5 four threads | 0.61 | 33.5x | 0.46 | 16.0x |

| E5 threads, M4 | 1 | 2 | 4 | 8 | 10 | 12 |
|---|---|---|---|---|---|---|
| ns per row | 1.52 | 0.91 | 0.46 | 0.30 | 0.28 | 0.28 |
| speedup | 1.00x | 1.70x | 3.29x | 5.10x | 5.41x | 5.39x |

| Build, M4 (median of 5) | E3 | E4 | E5 |
|---|---|---|---|
| default release | 2.13 | 1.41 | 0.45 |
| fat LTO, one codegen unit | 2.13 | 1.42 | 0.45 |
| LTO + `target-cpu=apple-m4` | 2.13 | 1.42 | 0.45 |
| LTO + `target-cpu=native` | 2.14 | 1.43 | 0.46 |
| LTO + profile-guided optimization | 2.29 | 1.42 | 0.45 |

- **The ladder is half as tall on the M4**: 16 times against 33.5. The starting point is already 2.8 times faster (a wide core and fast memory hide much
  of what a row layout and `std` maps cost), while the best version is only 1.3 times faster than the VM's.
- The same changes help in the same order up to v2. The fused loop with branches is kept here, and the direct array, which was worth 1.6 times on the
  VM, is worth 1.13.
- Threads stop paying at 8, the number of performance cores: the 4 efficiency cores add 5%, and then nothing.
- **Compiler settings again did nothing**, and profile-guided optimization made E3 7% slower, as it did on x86. The M4 is the default target of an Apple
  build already, so `target-cpu` had little to add.

## Not done

BOLT, a larger query with many operators where PGO could matter, SIMD in the pass (the gather for the region lookup does not vectorize well), a per-thread NUMA-aware split, and a comparison against an engine written by someone else.
