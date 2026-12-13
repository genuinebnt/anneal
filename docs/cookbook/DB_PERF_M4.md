# Database performance work to run on the MacBook Pro M4

Companion to [DB_PERF_PLAN](DB_PERF_PLAN.md). The cloud VM is x86-64, has 4 vCPUs, one NUMA node and no hardware counters, and runs
neither macOS tools nor Windows. Each crate is written and tested on the VM; the rows below are what only the M4 can show. Written
2026-12-13 from the plan, before any crate existed. Add a column of results to a crate's README and lesson when you run it, and
fill in the last column here. The M4 runs so far: MacBook Pro, Apple M4 Pro (8 performance and 4 efficiency cores, two clusters of 4
and one of 4), 24 GB, macOS 27.0, rustc 1.98.1, with another process holding one core throughout.

Apple silicon facts that change the results (from Apple and Arm documentation and the existing cookbook notes; check on the machine):
16 KiB pages, 128-byte cache lines, weaker memory ordering than x86, NEON (no AVX-512), unified memory, no `perf` or `io_uring` or
`O_DIRECT`, no core pinning (only QoS classes), and counters only through Instruments. Use `cargo test --release` and run each
crate's binary the same way as on Linux. Linux-only code is behind `cfg`, so the crates must still build and pass on macOS: that is
row zero for every crate.

| # | Crate | What to run on the M4 | Why the VM cannot | Expected difference to write down | Run on the M4 |
|---|---|---|---|---|---|
| all | every `cb-dbperf-*` | `cargo test --release -p <crate>` builds and passes on macOS | The VM only builds Linux | Linux-only modules skip with a stated reason | yes, 2026-12-13: all 16 build and pass on macOS 27 (`cb-dbperf-node-layout` did not build before; NEON added) |
| 0 | `cb-dbperf-workbench` | Profile the engine in Instruments (Time Profiler, CPU Counters); fill the top-down column from the counters it exposes; compare operator shares with the x86 table | No counters on the VM; no Instruments | IPC and cache-miss counts per operator; which operator is memory bound | yes, 2026-12-13: `xctrace` from the command line (Time Profiler, CPU Counters); no operator is simply memory bound, the filter and fused loop are branch bound |
| 0 | same | Layout-randomization A/B protocol and rank test on the M4's performance and efficiency cores; record the QoS class used | No heterogeneous cores here | The same code on a P core and an E core differs by a large factor: say which core ran | yes, 2026-12-13: efficiency cores 4.3 to 6.6 times slower; no pinning, cpus recorded |
| 1 | `cb-dbperf-node-layout` | Node-size sweep 64 B to 16 KiB; S-tree with NEON node search; branchless against branchy search | VM has AVX2 only; NEON never ran | 128-byte lines and 16 KiB pages move the best node size; NEON compares are 4 lanes of 32 bits | yes, 2026-12-13: results in the crate README |
| 2 | `cb-dbperf-prefetch-interleave` | Batch-size sweep 1 to 256; fixed against measured prefetch distance; `prfm` forms | Different memory latency and MLP | ClickHouse reports an `prfm` addressing form slower than no prefetch on Neoverse V1: check whether it holds on the M4 | yes, 2026-12-13: the `prfm` trap did not appear |
| 3 | `cb-dbperf-buffer-hotpath` | Page size 4 KiB against 16 KiB frames; latch cost per fix on 8 threads; huge pages are not available | 4 vCPUs, x86 atomics | `lock`-prefixed ops against LSE `ldadd`; cost per fix at 4, 8 and 10 cores | yes, 2026-12-13: no huge pages on this machine; a missing writer fence found and fixed |
| 4 | `cb-dbperf-commit-path` | fsync, `F_FULLFSYNC` and `fdatasync` equivalents on the internal SSD; group-commit sweep | The VM's disk is not the owner's; macOS `fsync` does not flush the drive cache, `F_FULLFSYNC` does | `fsync` returns very fast and is not durable; `F_FULLFSYNC` is much slower: record both | yes, 2026-12-13: `fsync` 49 us, `F_FULLFSYNC` 4 ms; four log files are slower than one |
| 5 | `cb-dbperf-vectorized-engine` | Vector-size sweep 64 to 16,384; selectivity crossover; compiled against vectorized | Different L1 (128 KiB data) and branch predictor | The best vector size is larger on the M4; the branchy-filter crossover moves | yes, 2026-12-13: no larger best size (flat from 512 up) and no crossover: bitmaps never win |
| 6 | `cb-dbperf-decode-kernels` | NEON bit-unpack and FOR decode GB/s; FastLanes-style scalar layout against hand NEON | NEON code only compiled on the VM | Scalar autovectorized code may already match NEON | yes, 2026-12-13: hand NEON is 1.7 to 3 times the scalar layout, which did not autovectorize |
| 7 | `cb-dbperf-join-aggregate` | Radix partition with write-combining; tagged-pointer table; pre-aggregation | Non-temporal stores and write-combining behave differently | Fewer gains from software write-combining; record the partition bits that win | yes, 2026-12-13: 8 partition bits; write-combining never won |
| 8 | `cb-dbperf-sort-kernels` | Radix against comparison sort; NEON merge; re-run the loser tree against the heap (it lost on x86 here, cause unmeasured) | No NEON run | Memory bandwidth is higher on the M4: the radix sort crossover moves earlier | yes, 2026-12-13: radix wins at every range; NEON merge added; the loser tree still loses |
| 9 | `cb-dbperf-direct-io` | `F_NOCACHE` path and `kqueue`/`dispatch_io` read loop in place of `O_DIRECT` and `io_uring` | Linux-only interfaces; the Mac cannot run them at all | Write the macOS equivalent rows; mark `io_uring` rungs "Linux only" | yes, 2026-12-13: `F_NOCACHE` and `kqueue` with POSIX aio (not `dispatch_io`); `io_uring` rungs are Linux only |
| 10 | `cb-dbperf-numa-placement` | Thread-per-core against shared: the M4 has no NUMA but has P and E clusters | The VM has one node and no clusters | Cluster effects replace socket effects; QoS hints replace pinning | yes, 2026-12-13: delegation wins at 8 and 12 threads; a QoS class is a hint |
| 11 | `cb-dbperf-lsm-tuning` | Filter bits, block size and compaction sweeps on the M4's SSD | Different SSD and CPU | Tail latency under compaction differs with the SSD's own garbage collection | yes, 2026-12-13: table files added; the SSD tail effect under compaction did not appear (reads never overlapped writes) |
| 12 | `cb-dbperf-latches-timestamps` | Latch designs at 1 to 10 threads; timestamp allocator scaling; litmus-style check of the optimistic read protocol | x86 is strongly ordered, so a missing fence never fails here | An optimistic-read bug can fail only on ARM: run the stress tests many times | yes, 2026-12-13: a reader without its fence accepts torn records here |
| 13 | `cb-dbperf-memory-contexts` | Arena against system allocator; padded over-read buffers; zeroing cost | macOS system allocator differs from glibc | The "system" baseline is a different allocator: say so | yes, 2026-12-13: padded over-copy added; a cross-thread free costs nothing here |
| 14 | `cb-dbperf-capstone` | The whole before and after on the M4; PGO and LTO; x86 against ARM column | Only the M4 gives the ARM column | A table with both machines side by side | yes, 2026-12-13: 16x end to end (33.5x on x86); PGO and LTO did nothing |
| 15 | `cb-dbperf-ingest-kernels` | NEON structural classification of CSV and JSON lines against scalar | NEON never ran | No `movemask` on ARM: the bitmask extraction is a different instruction sequence | yes, 2026-12-13: JSON lines index added; one 64-byte fold is up to twice a fold per 16 |

Already waiting for the M4 from earlier phases (not repeated here): see section 7 of
[RUST_PERF_CHECKLIST](RUST_PERF_CHECKLIST.md). Run those first; the database crates reuse their instruments.

Windows is out of scope for this chapter: say so in each lesson rather than leave it silent.
