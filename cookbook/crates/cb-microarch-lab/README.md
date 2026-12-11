# cb-microarch-lab

Four things a core does that no instruction count shows: it waits on a chain of dependent operations, it stalls a load that
a store cannot feed, it splits a load that crosses a cache line, and it guesses wrong about a branch whose history is too
long. Each is measured in cycles per iteration, beside the prediction of `llvm-mca` where there is one, and beside the
instruction count from `valgrind` to show what a count misses.

This machine has no performance-monitoring unit, so there is no `perf stat`. Cycles are time multiplied by a clock that the
crate calibrates from a chain of dependent multiplies (`ghz`). Read a cycle count as good to about 10%, and read the shape of
each table as the finding.

## Run it

From the `cookbook/` folder:

```sh
cargo run --release -p cb-microarch-lab      # five tables, about 30 seconds
cargo test --release -p cb-microarch-lab     # 17 checks, a few seconds
```

`llvm-mca` and `valgrind` are optional. Their rows and checks say so and skip when the tool is missing.

## What the run shows

One x86-64 cloud VM (a recent Intel Xeon, 3.8 GHz by the calibration). Nothing was run on a Mac or on Windows.

| Experiment | Result |
|---|---|
| Sum of `f64`, 1 accumulator | 2.00 cycles per element, the latency of one add |
| 2, 4, 8, 16 accumulators | 1.01, 0.51, 0.37, 0.34: the cost falls until the core's ports are full |
| Same sum, `llvm-mca` | 4.04, 2.02, 1.01, 0.51, 0.50: the right shape, a latency twice too long for this core |
| Store then load, same size | 0.8 cycles per round: forwarded |
| Two 4-byte stores, one 8-byte load | 21 to 22 cycles per round: forwarding fails |
| Load inside a line, chained | 5.7 to 6.0 cycles |
| Load across a line, chained | 12.9 to 13.9 cycles |
| Branch on a pattern of period 2 or 8 | 1.6 cycles per element |
| Period 64 to 4096 | 3.4 to 3.5 cycles |
| Period 16,384 or longer, and random | 11 to 13 cycles |
| Same data, branchless | 0.5 cycles |
| Instructions, 1 vs 8 accumulators | 1.74 million vs 1.51 million: 13% fewer, for a loop about 5x faster |

## Mistakes the first version made

Both are kept in the doc comment of `ghz`, because both are the kind of mistake the lab exists to teach.

- A chain of `add reg, 1` ran at several adds per cycle, so the clock came out as 20 GHz. A newer core folds adds of a
  constant when it renames registers. A multiply cannot be folded.
- Independent calls to a 64-multiply chain overlapped in the out-of-order window, and the clock came out as 11 GHz. Each call
  now starts from the result of the one before.

## What was not run

No hardware counters, no `perf`, no `uiCA`, and nothing on Apple silicon or Windows. The profiler guide in the lesson for
Instruments, VTune, uProf and ETW is text, and is labelled as not run.
