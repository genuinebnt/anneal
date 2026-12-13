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
cargo run --release -p cb-dbperf-join-aggregate     # about 3 minutes
cargo test --release -p cb-dbperf-join-aggregate    # 5 checks
```

## What one run showed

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

## Not done

Parallel partitioning and per-thread tables (see `cb-parallel-query-morsel-exchange`), spilling, skew handling in the probe side, prefetching
the probe (`cb-dbperf-prefetch-interleave`), SIMD tag comparison, a tag with more than one bit per key, non-temporal stores for the scatter, and
the M4. See [DB_PERF_M4](../../../docs/cookbook/DB_PERF_M4.md).
