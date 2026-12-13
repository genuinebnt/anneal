# cb-dbperf-node-layout

Cache-conscious index nodes, measured. Crate 1 of the [database performance chapter](../../../docs/cookbook/DB_PERF_PLAN.md).

| Module | What |
|---|---|
| `search` | lower-bound over sorted `u32`: `std`, a textbook branchy loop, a branchless loop (checked and unchecked), Eytzinger layout with and without prefetch, a static B-tree with 16-key (64-byte) nodes searched with AVX2, NEON or a portable loop |
| `sweep` | the same static tree with nodes from 16 to 4,096 keys (64 B to 16 KiB), each node searched by a vector count or by a binary search inside it |
| `strpage` | a slotted page of string keys: plain, with the common prefix stored once, and with a 16-entry hint array of 4-byte heads |

Every search returns "the smallest key at least `x`" and is checked against `partition_point` on a sorted vector for sizes 0, 1, 2, 3, 15,
16, 17, 31, 32, 255, 256, 257, 4095, 4096, 4097 and 100,003, with queries below the minimum, above the maximum, equal to each key and one
either side. The pages are checked against `Vec::binary_search` on 400 random key sets (shared prefixes, a two-letter alphabet, keys that are
prefixes of each other, zero bytes, empty and one-key pages) with absent, truncated and extended targets.

## Run it

```sh
cargo run --release -p cb-dbperf-node-layout     # about 90 seconds
cargo test --release -p cb-dbperf-node-layout    # 6 checks, under a second
```

## What one run showed

The x86 tables first; the Apple M4 Pro run follows them.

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

## On the MacBook Pro (Apple M4 Pro)

Apple M4 Pro (8 performance and 4 efficiency cores), 24 GB, macOS 27.0, rustc 1.98.1, 128-byte cache lines, 16 KiB pages. Median of
3 runs. The machine was not quiet: another process kept one core at 100% throughout (load 4 to 6). Within the final three runs most
cells moved by a few percent; the few that moved more are the small-array latency rows.

| Keys, ns per lookup | std | branchy | branchless | Eytzinger | Eytz. + prefetch | static B-tree | B-tree + NEON |
|---|---|---|---|---|---|---|---|
| 4 KiB, throughput | 5.1 | 13.5 | 7.3 | 5.4 | 41 | 4.4 | 4.4 |
| 16 MiB, throughput | 54 | 91 | 78 | 34 | 80 | 15.0 | 15.1 |
| 128 MiB, throughput | 153 | 241 | 228 | 56 | 57 | 20.4 | 21.4 |
| 4 KiB, latency | 20 | 11 | 24 | 20 | 44 | 21 | 21 |
| 16 MiB, latency | 170 | 95 | 195 | 105 | 50 | 60 | 60 |
| 128 MiB, latency | 440 | 203 | 465 | 159 | 64 | 78 | 78 |

| Node size sweep, 128 MiB | 64 B | 128 B | 256 B | 512 B | 1 KiB | 2 KiB | 4 KiB | 16 KiB |
|---|---|---|---|---|---|---|---|---|
| levels | 7 | 5 | 5 | 4 | 4 | 3 | 3 | 3 |
| throughput, vector count | 21.2 | **18.0** | 29.5 | 46 | 72 | 95 | 173 | 754 |
| throughput, binary in node | 49 | **41** | 47 | 44 | 51 | 45 | 53 | 75 |
| latency, vector count | 81 | **68** | 72 | 68 | 90 | 102 | 182 | 779 |
| latency, binary in node | 107 | **99** | 110 | 108 | 125 | 120 | 144 | 204 |

- **The 128-byte node wins**, the M4's line size: 15% to 20% faster than 64 bytes at 128 MiB, and at 1 MiB and 16 MiB in throughput too (in
  latency at those sizes 256 bytes is a little better: 35 against 39 ns at 1 MiB, 53 against 56 at 16 MiB). The 16 KiB page does not move the best
  size up: a node that large is read line by line, and a binary search inside it is 4 times slower than the 128-byte count.
- **NEON by hand bought nothing**: the portable loop is autovectorized into the same compares (15.0 against 15.1 ns at 16 MiB, 20.4 against 21.4
  at 128 MiB). NEON compares 4 lanes of 32 bits and has no `movemask`, so the count is a sum of the masks.
- **The same loop can also go scalar.** The sweep's scan was first written as a plain loop over the node. Inlined into the descent, the compiler
  unrolled 16 keys into 16 scalar compares, each adding to the last, and throughput was about 3 times worse (33 against 10 ns at 1 MiB). The sweep
  counts with vector instructions on purpose, or it would have measured the code generator instead of the node size.
- **The branch is a prefetch.** A branchy search (a real branch: the compiler makes a plain `if` a conditional move, so each arm holds a
  comment-only assembly block) is the slowest in throughput in cache (13.5 against 5.1 ns for `std`) and the fastest of the sorted-array searches
  when each query waits for the last (203 against 440 ns at 128 MiB): the predictor guesses a child and starts its load early. It is right half the time.
- **Prefetching past the end of the array is expensive here.** Eytzinger with prefetch is 8 times slower than without it on a 4 KiB array (41
  against 5.4 ns) and still slower at 16 MiB (80 against 34). The loop prefetches index `16 * k`, which is beyond the array near the leaves. A
  standalone copy of the loop with the index clamped to `n` ran at 7.6 ns against 77 ns unclamped on 1,024 keys, and at 26 ns on 4 M keys, faster than no prefetch
  (34). A prefetch that misses the TLB is not free on this core. The x86 run did not show it (8.9 against 7.7 ns at 4 KiB). The crate's loop is
  left as it was so the two machines run the same code.
- The hand-written branchless loop still loses to `std` (7.3 against 5.1 ns in cache, 228 against 153 at 128 MiB), but by far less than the 4 times
  of the x86 run.
- Pages of 70 string keys: the same bytes (3,010, 1,285, 1,357), but **truncation does not make a lookup faster here**: 45 ns plain, 48 truncated,
  50 with hints, against 246, 211 and 198 on the VM. It still halves the page.

## Not done

Hardware counters (cache and branch misses), a clamped or tuned prefetch distance for Eytzinger, a dynamic B-tree with inserts using
these layouts (see `cb-disk-btree-on-buffer-pool`), SIMD search in string pages, fence keys and suffix truncation across a split. See
[DB_PERF_M4](../../../docs/cookbook/DB_PERF_M4.md).
