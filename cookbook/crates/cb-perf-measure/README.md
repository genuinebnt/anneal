# cb-perf-measure

A way to find out why a program is slow and to prove that a change made it faster. It holds the instruments (a benchmark
harness, a latency histogram, counters, an assembly fact checker) and one workload, a log scanner, that you take through the
loop: measure, find the cost, fix it, measure again.

The scanner starts at about 490 ns per line and ends at about 38. The path there includes a fix worth almost nothing, and the
crate keeps it, because a measured "almost nothing" is as useful as a measured win.

## Run it

From the `cookbook/` folder:

```sh
cargo run --release -p cb-perf-measure     # the whole story, eight sections, about 40 seconds
cargo test --release -p cb-perf-measure    # 51 checks; timing checks assert a direction with a wide margin
```

The tests also pass without `--release`. The timing numbers in this file come from one 4-core cloud virtual machine. Yours will
differ in size; the order of the rows should not.

## What the run shows

**The workload, measured.** 200,000 log lines, 18 MB, about 10% of them `ERROR` or `WARN`.

| Variant | ns per line | Noise (MAD) | Allocations per line | Against the previous row |
|---|---|---|---|---|
| `naive` | 489 | 2.2% | 15.1 | baseline |
| `borrowed` | 73 | 1.4% | 0 | 6.4x faster (p = 1e-9) |
| `bytes` | 69 | 6.6% | 0 | 1.06x faster (p = 5e-7) |
| `skipping` | 38 | 3.2% | 0 | 1.8x faster (p = 1e-9) |

The `bytes` row moved between runs. In an earlier run it was 76 ns and "no difference" (p = 0.12). A 5% effect inside 6%
of noise is not a result. The gate in `regression.rs` needs a minimum effect for this reason.

**Where the naive version spends its time**, found by ablation (run the loop in stages and subtract):

| Stage | Cost of this stage |
|---|---|
| split the text into lines | 30 ns |
| copy each line into a `String` | 12 ns |
| split into fields and copy each field into a `String` | **373 ns** |
| upper-case the level | 33 ns |
| parse the latency | 1 ns |
| update the hash map | 41 ns |

Three quarters of the time is the `Vec<String>` of fields. That is why `borrowed` is the big win, and why replacing the
hasher (`bytes`) bought almost nothing: the whole map update was 41 ns of 490.

**A load test that hides a stall.** One request in 400 stalls for 60 ms. The closed-loop tester reports a p99 of 0.10 ms. The
open-loop tester, which charges each request from the moment it was due, reports a p99 of 57.7 ms.

**Cargo profiles**, one program built six ways:

| Profile | Build | Binary | Run |
|---|---|---|---|
| dev | 0.3 s | 4,807 KB | 2,437 ms |
| release | 0.5 s | 467 KB | 77 ms |
| release, strip | 0.4 s | 359 KB | 81 ms |
| release, `opt-level = "z"` | 0.4 s | 358 KB | 325 ms |
| release, fat LTO, one codegen unit, `panic = "abort"` | 2.8 s | 322 KB | 47 ms |
| release, debug info | 0.5 s | 4,614 KB | 49 ms |

Read the run column with care. Release with debug info runs the same machine code as plain release, yet it took 49 ms
here and 77 ms there. In an earlier run every release row was within 3 ms of 75. The spread is the machine (a shared cloud
core), not the build. Size and build time are reliable; a 30% difference in one run of one binary is not.

Size-optimized code is four times slower, and fat LTO costs five times the build time for 10% less binary. Neither is wrong.
Each is a trade, and the table shows its price.

**Hardware counters were unavailable on the machine that produced these numbers.** It is a virtual machine with no
performance-monitoring unit, so `counters` reported why instead of printing zeros. On bare metal or a VM that passes the PMU
through, section 4 prints cycles, instructions, branch misses and cache misses per line, and the IPC. Do not trust any
counter table you did not see produced on hardware.

## Reading order

| File | What it holds |
|---|---|
| `src/stats.rs` | Median, MAD, quantiles, the outlier rule, and the Mann-Whitney rank test. |
| `src/harness.rs` | Calibration of the batch size, warm-up, `black_box`, and the cost of the clock itself. |
| `src/regression.rs` | Baseline files and the gate: a difference must be statistically real and large enough to matter. |
| `src/histogram.rs` | A log-linear latency histogram with 3% error, and the back-fill for coordinated omission. |
| `src/openloop.rs` | Closed-loop and open-loop load against one server, with a stall injected. |
| `src/counters.rs` | `perf_event_open` from Rust: how to count, and how to say "unavailable" honestly. |
| `src/rusage.rs` | Page faults, context switches and peak memory from the kernel, with no special permission. |
| `src/env.rs` | What on this machine makes timings untrustworthy, and pinning a thread to a core. |
| `src/alloc.rs` | A per-thread counting allocator. |
| `src/asm.rs` | Compile source to assembly and ask: is there a bounds check, is there SIMD, what is called? |
| `src/ablation.rs` | Profile without a profiler by running the work in stages. |
| `src/scanner.rs` | The workload, its contract and the four versions. |
| `src/profiles.rs` | The six Cargo profiles. |
| `src/main.rs` | The whole story as one program. |
| `tests/scanner.rs` | Every variant against the naive one on 2,000 random inputs, and exact allocation counts. |

## Platforms

Linux runs everything. `getrusage` also works on macOS. Hardware counters, thread pinning by core number and the `/sys`
probes are Linux only; elsewhere they return an error that names the tool to use instead (Instruments on macOS, Windows
Performance Recorder and Analyzer on Windows). Those tools were not run for this crate.

## Footguns this crate was built to show

- A benchmark whose result nobody reads is deleted by the optimizer. Every measured result goes through `black_box`.
- A test that writes to memory nobody reads is deleted too. While writing the page-fault test, the first version measured zero
  faults for exactly this reason.
- The mean moves when one sample is an outlier; the median does not. When more than half the samples are equal, the MAD is zero
  and flags everything, so the outlier rule falls back to the mean absolute deviation.
- A p-value says a difference is real, not that it matters. With 400 samples a 1% shift is "significant". The gate also
  requires a minimum effect.
- A bounds check present in the assembly is not a bounds check in the loop. The compiler often hoists it. Look at where it is.
- `perf_event_open` can fail for three different reasons, and a counter that is quietly zero is worse than an error.
