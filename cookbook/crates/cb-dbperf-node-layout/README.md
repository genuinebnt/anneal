# cb-dbperf-node-layout

Cache-conscious index nodes, measured. Crate 1 of the [database performance chapter](../../../docs/cookbook/DB_PERF_PLAN.md).

| Module | What |
|---|---|
| `search` | lower-bound over sorted `u32`: `std`, a branchless loop (checked and unchecked), Eytzinger layout with and without prefetch, a static B-tree with 16-key (64-byte) nodes searched with AVX2 or a portable loop |
| `strpage` | a slotted page of string keys: plain, with the common prefix stored once, and with a 16-entry hint array of 4-byte heads |

Every search returns "the smallest key at least `x`" and is checked against `partition_point` on a sorted vector for sizes 0, 1, 2, 3, 15,
16, 17, 31, 32, 255, 256, 257, 4095, 4096, 4097 and 100,003, with queries below the minimum, above the maximum, equal to each key and one
either side. The pages are checked against `Vec::binary_search` on 400 random key sets (shared prefixes, a two-letter alphabet, keys that are
prefixes of each other, zero bytes, empty and one-key pages) with absent, truncated and extended targets.

## Run it

```sh
cargo run --release -p cb-dbperf-node-layout     # about 70 seconds
cargo test --release -p cb-dbperf-node-layout    # 5 checks, under a second
```

## What one run showed

4 vCPU x86-64 VM with AVX2, ns per lookup, median of 12. **Throughput** = independent queries (the CPU overlaps their misses);
**latency** = each query waits for the previous answer. Run to run these moved by 10 to 30 percent; rows far apart are reliable, rows
within 20 percent are not.

| Keys | std | Eytzinger | Eytz. + prefetch | static B-tree | B-tree + AVX2 |
|---|---|---|---|---|---|
| 4 KiB, throughput | 10 | 7.7 | 8.9 | 15.9 | 12.5 |
| 16 MiB, throughput | 198 | 56 | 50 | 45 | 37 |
| 128 MiB, throughput | 322 | 206 | 93 | 62 | 55 |
| 4 KiB, latency | 25 | 26 | 26 | 28 | 24 |
| 16 MiB, latency | 730 | 155 | 153 | 73 | 66 |
| 128 MiB, latency | 912 | 640 | 259 | 108 | 92 |

- In cache, nothing matters much and the plain `std` search is as good as anything. Out of cache the layout is the whole story: the static
  B-tree at 128 MiB is 10x faster than `std` in latency (92 against 912 ns) because it reads one cache line per level, and a 16-ary tree of
  2^25 keys has 7 levels against 25 for a binary search.
- Eytzinger needs its prefetch: without it, latency at 128 MiB is 640 ns, with it 259.
- SIMD in the node helps by a quarter to a third at every size (12.5 against 15.9 ns in cache).
- **Honest negative 1:** our hand-written branchless loop is 4x slower than `std::binary_search` in cache (40 against 10 ns) and removing
  the bounds checks changed nothing. Out of cache it beats `std` in latency at 16 MiB (517 against 730) and loses elsewhere. We did not
  find the reason; the assembly was not read here. To do: read both with `cargo asm` and `llvm-mca` on the M4.
- **Honest negative 2:** the static B-tree is slower than Eytzinger in a 4 KiB array (12.5 against 7.7 ns throughput): at that size every
  line is cached and the SIMD compare plus popcount costs more than a few predicted branches.
- Pages of 70 string keys (80 MB over 20,000 pages): plain 3,010 bytes and 246 ns per search; prefix-truncated 1,285 bytes and 211 ns;
  with hints 1,357 bytes and 198 ns. Truncation more than halves the page; hints save a further 6 percent on 70-key pages. Hints
  matter more on larger pages; the run did not test one.

## Not done

Hardware counters (cache and branch misses), AArch64 and NEON (the 16 keys are four NEON registers, `vcltq_u32` plus a horizontal add),
the M4's 128-byte lines and 16 KiB pages (the best node may be 32 keys), prefetch distance sweep, a dynamic B-tree with inserts using
these layouts (see `cb-disk-btree-on-buffer-pool`), SIMD search in string pages, fence keys and suffix truncation across a split. See
[DB_PERF_M4](../../../docs/cookbook/DB_PERF_M4.md).
