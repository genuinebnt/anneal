# cb-dbperf-numa-placement

Placement for a multi-node machine, tested on a one-node VM. Crate 10 of the [database performance chapter](../../../docs/cookbook/DB_PERF_PLAN.md).

**This VM has one NUMA node (4 CPUs on node 0). No remote-memory cost can be measured here.** What the crate does instead:
reads the topology, models the scheduling and placement decisions with explicit assumptions, and measures the parts that are real on one node (cache-line sharing and routing cost, parallel first touch).
Every number about remote memory below is a model output, not a measurement. The real NUMA rows are listed for a multi-node host in [DB_PERF_M4](../../../docs/cookbook/DB_PERF_M4.md), where the M4 has no NUMA but has performance and efficiency clusters instead.

| Module | What |
|---|---|
| `topology` | parses kernel CPU lists (`0-3,8,10-11`) and reads `/sys/devices/system/node/node*/cpulist`; falls back to one node |
| `sim` | a deterministic model: morsels live on nodes, workers sit on nodes, a remote morsel costs a factor more, a node's memory serves a fixed number of readers at full speed; policies `Naive` (next morsel in order) and `LocalFirst` (own node first, steal from the fullest node); placements `FirstTouchOneNode`, `Interleaved`, `Partitioned` |
| `cluster` | one cache line handed back and forth between two threads under a chosen macOS quality-of-service class, with the cpus each was seen on |
| `delegate` | three real ways to update a table of counters from several threads: `shared` (atomics on one table), `delegated` (a thread owns slots by key modulo threads, applies its own and sends the rest in batches to the owner over channels), `owned` (the upper bound, where every thread touches only its own keys) |

Checks (`tests/oracle.rs`, 9, the ninth: a ping-pong under either class hands the line over and reports where each side ran): CPU lists parse and bad ones are refused; a topology is built from lists in node order and the real one is sane; the scheduler runs every morsel exactly once under all 6 placement and policy pairs and sizes 0 to 1,000;
local-first on partitioned data reads nothing remotely and beats naive; data all on one node is not fixed by scheduling; with no remote penalty and plenty of bandwidth placement does not matter;
interleaved data read in order is about half remote (an earlier version showed 0 percent: identical workers marched in lock step and picked their own parity by accident, so each morsel now gets a fixed 0 to 40 percent jitter);
shared, delegated and owned all apply every update exactly once, at 1, 2 and 4 threads, uniform and skewed.

## Run it

```sh
cargo run --release -p cb-dbperf-numa-placement                # about 5 seconds
cargo run --release -p cb-dbperf-numa-placement -- clusters    # part 5 alone (macOS)
cargo test --release -p cb-dbperf-numa-placement               # 9 checks
```

## What one run showed

The VM's figures first; the Apple M4 Pro run follows them.

**Model** (2 nodes, remote factor 1.6, and 4 nodes, remote factor 2.0; 4 workers per node; 4,000 morsels; "vs ideal" counts the 1.2 mean jitter, so 1.20x is perfect):

| Nodes | Placement | Naive | LocalFirst | Remote reads, naive / local-first |
|---|---|---|---|---|
| 2 | all data on node 0 (first touch by a loader) | 2.95x | 2.95x | 39% / 39% |
| 2 | interleaved | 1.65x | 1.20x | 48% / 0% |
| 2 | partitioned by range | 2.95x | 1.20x | 39% / 0% |
| 4 | all data on node 0 | 7.68x | 7.68x | 59% / 59% |
| 4 | interleaved | 2.39x | 1.21x | 77% / 0% |
| 4 | partitioned by range | 7.63x | 1.21x | 59% / 0% |

**Real, on one node**: 1 M counters, one cache line each in the shared table, 4 M operations per thread, Mops/s in total:

| Threads | Keys | shared atomics | delegated | owned |
|---|---|---|---|---|
| 1 | uniform | 37.8 | 51.5 | 104 |
| 4 | uniform | 157 | 133 | 663 |
| 1 | hot (80% on 1%) | 55.9 | 63.9 | 171 |
| 4 | hot | 149 | 147 | 779 |

First touch of 1 GiB: filled by one thread 0.43 s, by the four threads that later scan it 0.13 s; the scan afterwards took 0.027 s and 0.026 s.

- Where the data lives mattered more than how the work was scheduled, in the model. With all data on one node, local-first was exactly as slow as naive (2.95x and 7.68x ideal): the memory of one node is the bottleneck and half of the readers are remote besides. Local-first helped only when data was spread across nodes (1.65x to 1.20x, and 2.39x to 1.21x): it cut remote reads to zero. The remote factors (1.6 and 2.0) and the bandwidth cap are assumptions, not measurements of any machine.
- On one node, delegation did not beat shared atomics: at 4 threads it was 133 against 157 Mops/s on uniform keys and equal (147 against 149) on hot ones. The routing cost, a channel batch per remote key, was as large as the cache-line bouncing it avoided. It could win when the line traffic crosses a socket link, where a shared line costs far more than here. That is not shown.
- **The `owned` column is not a clean measure of partitioning**: it also holds 8-byte counters packed per thread against 64-byte padded slots in the shared table, so it runs from much smaller, cache-friendly memory. Read it as an upper bound that mixes two effects.
- Parallel first touch cut the fill from 0.43 to 0.13 s, which is just four threads writing; the later scan was the same (0.027 against 0.026 s), because on one node every page is local whichever thread wrote it first. On a multi-node host the scan would differ. It was not measured.

## On the MacBook Pro (Apple M4 Pro)

Apple M4 Pro: no NUMA. Two clusters of 4 performance cores (cpus 4 to 11) and one of 4 efficiency cores (0 to 3), each with its own
second-level cache; 24 GB, macOS 27.0, rustc 1.98.1. Median of 3 runs; the machine was not quiet (another process held one core at 100%).
Clusters stand where sockets would, and a quality-of-service class stands where pinning would.

| Threads | 1 | 2 | 4 | 8 | 12 |
|---|---|---|---|---|---|
| uniform keys: shared / delegated | 157 / 243 | 444 / 241 | 247 / 305 | 403 / 538 | 432 / 566 |
| hot keys: shared / delegated | 219 / 242 | 506 / 142 | 340 / 251 | 184 / 425 | 213 / 581 |

(Mops/s in total; `owned`, the upper bound, ran from 894 to 8,494.)

| One line, there and back | ns per round trip |
|---|---|
| both on one performance cluster | 71 to 80 |
| across the two performance clusters | 246 (only 2 of 200 pairs in one run of an earlier set landed there) |
| one user-interactive, one background thread | 445 to 545 |
| both background | 470 to 550 |

| 4 threads, each taking the class itself | shared | delegated | owned |
|---|---|---|---|
| user-interactive, uniform / hot (Mops/s) | 232 / 184 | 345 / 360 | 3,035 / 5,377 |
| background, uniform / hot (Mops/s) | 143 / 192 | 125 / 169 | 1,341 / 1,947 |

- **Delegation wins at 8 and 12 threads** (hot keys: 581 against 213 Mops/s), which on the one-node VM it never did: once the threads span
  clusters, a shared line costs more than a message. That is the multi-socket argument on one chip. At 2 threads it still loses.
- **A class is a hint, not a pin.** Background workers ran up to 2.8 times slower (the hot shared table was not slower) and were often seen on the
  efficiency cores, but also on performance cores. A pair of background threads cost as much as a mixed pair, so one of the two was not beside
  the other on the efficiency cluster; user-interactive threads were sometimes seen on efficiency cores. Report the cpus, and do not read a number as "the E-core number".
- **A new thread does not take its creator's class.** The first version set the class on the starting thread only, and the background table matched
  the user-interactive one. Each worker sets it itself.
- The first-touch table (part 4) is not comparable here: the second fill ran about 15 times faster than the first, more than four threads can give,
  most likely because the allocator handed back the first buffer's pages (not checked).

## Not done

Pinning threads and binding memory (needs `sched_setaffinity`, `mbind` or `libnuma`, not in std), a real multi-node run, interleaved allocation (`numactl --interleave`), `hugepage` placement, NUMA-aware morsels in a real executor (see `cb-parallel-query-morsel-exchange`), and a multi-socket host. See [DB_PERF_M4](../../../docs/cookbook/DB_PERF_M4.md).
