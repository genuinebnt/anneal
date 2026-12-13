# cb-dbperf-join-aggregate

Hash join and group-by, tuned. Crate 7 of the [database performance chapter](../../../docs/cookbook/DB_PERF_PLAN.md).

| Module | What |
|---|---|
| `join` | three tables behind one trait: chained (directory + entry array), flat (open addressing), tagged (chained, with a 16-bit Bloom tag in the top of each 64-bit directory entry); `probe` and a `std::HashMap` oracle |
| `radix` | partition both sides by hash bits and join per partition; plain scatter and 8-entry write-combining buffers |
| `agg` | group-by SUM with `std::HashMap`, a flat growing table, and a direct-mapped pre-aggregation cache in front of the table |

Checks: all join variants (and radix with 0, 1, 3, 6 bits, plain and write-combining) equal the oracle for build and probe sizes from 0 up
to 20,000 including empty sides; every partitioner keeps every row exactly once; tags never reject a present key (tags are OR-ed) and reject
absent keys; the aggregations equal a `BTreeMap` for skewed and single-group inputs and for cache sizes 1 to 4,096.

## Run it

```sh
cargo run --release -p cb-dbperf-join-aggregate     # about 2 minutes on the M4, longer on the VM
cargo test --release -p cb-dbperf-join-aggregate    # 5 checks
```

## What one run showed

The x86 tables first; the Apple M4 Pro run follows them.

4 vCPU x86-64 VM; ns per probe row unless stated. Run to run this moved by 10 to 40 percent (the 2^23 flat probe read 44, 50 in two runs).

| Probe, half the probes absent | 2^14 build | 2^18 (8 MiB) | 2^23 (256 MiB) |
|---|---|---|---|
| chained | 10.7 | 22.9 | 32.8 |
| flat | 15.3 | 23.1 | 50.5 |
| tagged | 9.5 | 14.7 | 35.2 |

| 2^23 build, by share of absent probe keys | 0% | 50% | 90% | 99% |
|---|---|---|---|---|
| chained | 32.8 | 40.8 | 24.3 | 22.7 |
| flat | 25.3 | 47.0 | 59.0 | 43.6 |
| tagged | 54.7 | 31.4 | 21.9 | 16.9 |

- No table won everywhere. Flat is best when every probe finds its key (25 against 33 and 55 ns) and worst when most probes miss (an
  absent key walks a probe sequence). The tag reverses that: at 99 percent absent the tagged table took 17 ns against 44 for flat,
  because most probes end at the directory entry without reading an entry. When every key is present the tag is pure overhead
  (55 against 25 ns): a second dependent miss (directory, then entry).
- A tag is a bet on how many probes will miss. Joins against a filtered dimension, anti-joins and the probe side of a semi-join are such cases.
- Whole join including partitioning, half absent: one big table 133 ns a probe at 2^23 build rows against 71 with 8 radix bits (1.9x). At 2^21 the gain was
  44 to 36; at 2^18 (the table fits in L2) none. Partitioning costs a pass over both inputs, and pays when it saves misses.
- **Honest negative:** write-combining buffers were no faster than a plain scatter into 256 partitions (77 against 71 ns at 2^23, 38 against 36 at
  2^21), and 1,024 partitions with them were slower still. The scatter targets of 256 partitions fit the cache and TLB already; the buffers pay
  when the fan-out grows past that, which was not reached or located here.
- **A bug the first run found:** the per-partition table used the same top hash bits as the partitioner, so every key in a partition
  landed in a few slots: 435 ns a probe against 25. A salt XORed into the key before hashing fixed it, and a test now builds the table
  both ways and asserts the longest run of occupied slots is more than 20 times worse unsalted.
- Group-by, 8 M rows, ns a row: the flat table beat `std::HashMap` 2 to 5x at 16 to 262,144 groups (2.7 against 8.5; 1.6 against 8.1; 10.3 against 30.5), and 1.25x at
  8 M groups (112 against 141), where both are memory bound. **Pre-aggregation did not help** (16 groups: 2.9 against 2.7; 90 percent on 64 hot keys: 16.0
  against 15.7), because the hot keys of the big table are already in cache. It would help when the big table is itself far out of cache and skew
  is high; that case was not built.

## On the MacBook Pro (Apple M4 Pro)

Apple M4 Pro (8 performance and 4 efficiency cores), 24 GB, macOS 27.0, rustc 1.98.1. Median of 3 runs; the machine was not quiet
(another process held one core at 100%). Spreads were mostly a few percent. ns per probe row.

| Probe, half absent | 2^14 build | 2^18 (8 MiB) | 2^21 (64 MiB) | 2^23 (256 MiB) |
|---|---|---|---|---|
| chained | 8.6 | 9.5 | 16.0 | 19.4 |
| flat | 11.9 | 14.0 | 39.7 | 66.9 |
| tagged | 6.8 | 7.4 | 13.2 | 15.7 |

| 2^23 build, by share of absent probe keys | 0% | 50% | 90% | 99% |
|---|---|---|---|---|
| chained | 13.1 | 19.2 | 14.6 | 11.4 |
| flat | 10.5 | 66.2 | 46.4 | 42.4 |
| tagged | 16.4 | 15.6 | 9.1 | 6.7 |

| Whole join, ns per probe row | one table | radix 8 | radix 8, WC | radix 10, WC |
|---|---|---|---|---|
| 2^18 build | 14.3 | 9.9 | 10.8 | 11.8 |
| 2^21 | 43.3 | 13.6 | 14.9 | 15.8 |
| 2^23 | 87.6 | 22.7 | 25.1 | 27.6 |

| Partition bits, 2^23 build | 4 | 6 | 8 | 10 | 12 | 14 |
|---|---|---|---|---|---|---|
| join, plain scatter | 31.6 | 23.4 | **22.6** | 24.3 | 28.8 | 33.4 |
| join, write-combining | 34.9 | 25.8 | 25.0 | 27.6 | 34.7 | 38.0 |
| scatter alone, plain | 1.85 | 1.35 | 1.47 | 2.14 | 3.52 | 5.80 |
| scatter alone, write-combining | 2.84 | 2.19 | 2.32 | 3.34 | 5.35 | 7.13 |

| Group-by, 8 M rows, ns a row | `std` map | flat | flat + pre-aggregation |
|---|---|---|---|
| 16 groups | 4.6 | 0.7 | 0.8 |
| 4,096 | 4.9 | 1.0 | 2.5 |
| 262,144 | 8.0 | 2.5 | 3.9 |
| 8 M, uniform | 46.5 | 34.9 | 40.5 |
| 8 M, 90% on 64 keys | 9.5 | 6.8 | 7.2 |

- **Partition with 8 bits** (6 to 8 are within 4% of each other). Partitioning is worth much more here than on the VM: 87.6 to 22.7 ns at 2^23 (3.9x against 1.9x).
- **Write-combining never won**, at any fan-out up to 16,384 partitions: the scatter alone was 1.2 to 1.6 times slower with it. The expectation
  was fewer gains on this machine; there were none. This code stages in ordinary memory and copies with `extend_from_slice`; non-temporal stores
  were not tried.
- The tag still wins when probes miss (6.7 against 42.4 ns for flat at 99% absent) and still costs when they all hit (16.4 against 10.5).
- Pre-aggregation still does not pay, and costs 2.5 times at 4,096 groups.

## Not done

Parallel partitioning and per-thread tables (see `cb-parallel-query-morsel-exchange`), spilling, skew handling in the probe side, prefetching
the probe (`cb-dbperf-prefetch-interleave`), SIMD tag comparison, a tag with more than one bit per key, non-temporal stores for the scatter (`stnp` on
AArch64 was not tried). See [DB_PERF_M4](../../../docs/cookbook/DB_PERF_M4.md).
