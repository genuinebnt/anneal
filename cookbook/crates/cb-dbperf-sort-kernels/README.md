# cb-dbperf-sort-kernels

Sort kernels for a database operator. Crate 8 of the [database performance chapter](../../../docs/cookbook/DB_PERF_PLAN.md).

| Module | What |
|---|---|
| `keys` | the comparator a naive engine runs, an order-preserving byte encoding (sign flip, float transform, NULL flag, escaped strings, DESC by inversion), and a 16-byte packed key with a comparator fix-up for ties |
| `radix` | LSD radix sort on u64, 8-bit digits, one scan for all histograms, passes over constant bytes skipped |
| `merge` | k-way merge with a `BinaryHeap` and with a loser tree; two-way merges (a branch per key, conditional selects, and a NEON merge network) and a cascade of them |
| `topk` | smallest k by bounded heap, by `select_nth_unstable`, by full sort, and by a sampled threshold filter |

Checks (`tests/oracle.rs`, 8, the eighth: every two-way kernel and the cascade equal sorting, at lengths around the NEON block, with ties and `u64::MAX`): both key encodings order 300-row random tables (NULLs, -0.0 and 0.0, strings with NUL bytes, many ties) exactly like the
comparator; a string with a NUL sorts before its longer neighbour; radix equals `std` for 6 sizes and 6 key widths and runs the expected number of
passes; both merges equal sorting the concatenation for 0 to 69 runs including empty ones and `u64::MAX`; the four top-k methods agree for edge sizes.

## Run it

```sh
cargo run --release -p cb-dbperf-sort-kernels     # about 2 minutes
cargo test --release -p cb-dbperf-sort-kernels    # 8 checks
```

## What one run showed

The x86 tables first; the Apple M4 Pro run follows them.

4 vCPU x86-64 VM, ns per row or key, timings moved 10 to 40 percent between runs.

| ORDER BY a, b DESC NULLS FIRST, s | comparator | bytes per row | packed u128 |
|---|---|---|---|
| 65,536 rows | 56 | 154 | 63 |
| 1 M rows, 1 M distinct a | 118 | 280 | 93 |
| 1 M rows, 64 distinct a | 159 | 223 | 115 |

| u64 sort, 4 M keys | std | LSD radix |
|---|---|---|
| range 2^8 | 8.7 | 11.1 (1 pass) |
| 2^16 | 15.1 | 14.3 (2) |
| 2^32 | 21.1 | 17.2 (4) |
| 2^64 | 21.0 | 26.3 (8) |

| k-way merge, 4 M keys | heap | loser tree |
|---|---|---|
| 2 runs | 13.0 | 12.3 |
| 8 | 23.5 | 29.2 |
| 64 | 45.7 | 63.3 |
| 512 | 55.3 | 91.6 |

| smallest k of 4 M | heap | partial | full sort | sample + partial |
|---|---|---|---|---|
| 10 | 0.43 | 3.44 | 18.5 | 0.41 |
| 1,000 | 0.52 | 3.56 | 18.5 | 0.45 |
| 100,000 | 8.5 | 3.9 | 19.2 | 4.3 |
| 2,000,000 | 283 | 12.4 | 20.9 | 12.6 |

- A packed 16-byte key beat the comparator only at 1 M rows with many distinct leading values (93 against 118 ns). With many ties, the fix-up
  pass and the truncation (the string is not in the packed key) ate the gain. Allocating one `Vec<u8>` per row was 1.5 to 2.5 times slower than the
  comparator, so "normalize keys" is not free: the win comes from fixed-width keys in one buffer, not from the encoding alone.
- `std`'s `sort_unstable` is strong. LSD radix won only at 32 bits or fewer (17 against 21 ns) and lost at 8 bits and at 64 bits, where 8 passes of
  scatter cost more than the comparison sort. Skipping constant bytes is what made the narrow ranges competitive.
- **Honest negative:** the loser tree was slower than the binary heap for 8 runs or more (92 against 55 ns at 512 runs), the opposite of the textbook
  claim. The likely cause is this implementation: each comparison looks up the head through `Option` and bounds checks, and the replay loop has a
  data-dependent branch per level. The cause was not measured (no branch counters on this VM). A tree that caches keys in the nodes is the next try.
- Top-k: the heap wins for small k because after warm-up almost no key enters it (0.43 ns a key against 18.5 for a full sort), and falls apart at
  large k (283 ns at k = 2 M) where `select_nth_unstable` wins. The crossover sat between k = 1,000 and 100,000. A sampled threshold, which drops
  most keys with one compare before a partial sort, matched the heap at small k and the partial sort at large k.

## On the MacBook Pro (Apple M4 Pro)

Apple M4 Pro (8 performance and 4 efficiency cores), 24 GB, macOS 27.0, rustc 1.98.1. Median of 3 runs; the machine was not quiet
(another process held one core at 100%). ns per row or key; spreads within 2 percent.

| ORDER BY a, b DESC NULLS FIRST, s | comparator | bytes per row | packed u128 |
|---|---|---|---|
| 65,536 rows | 28 | 67 | 51 |
| 1 M rows, 1 M distinct a | 61 | 127 | 59 |
| 1 M rows, 64 distinct a | 82 | 125 | 70 |

| u64 sort, 4 M keys | `std` | LSD radix |
|---|---|---|
| range 2^8 | 3.8 | 2.4 (1 pass) |
| 2^16 | 7.5 | 2.9 (2) |
| 2^32 | 10.8 | 3.9 (4) |
| 2^64 | 10.8 | 6.1 (8) |

| k-way merge, 4 M keys | heap | loser tree | cascade, branchy | cascade, branchless | cascade, NEON network |
|---|---|---|---|---|---|
| 2 runs (one pass) | 8.2 | 6.7 | 3.0 | 2.0 | 1.27 |
| 8 | 14.3 | 19.8 | 9.3 | 6.1 | 4.0 |
| 64 | 23.6 | 42.5 | 18.6 | 12.2 | 7.8 |
| 512 | 29.2 | 69.3 | 27.8 | 18.2 | 11.6 |

| smallest k of 4 M | heap | partial | full sort | sample + partial |
|---|---|---|---|---|
| 10 | 0.50 | 0.95 | 10.8 | 0.28 |
| 1,000 | 0.55 | 0.95 | 10.8 | 0.29 |
| 100,000 | 7.7 | 1.14 | 10.8 | 1.14 |
| 2,000,000 | 63.5 | 5.8 | 10.8 | 5.8 |

- **Radix wins at every key range here**, including 8 and 64 bits where it lost on the VM: the scatter passes are cheap with this memory, and
  `std`'s comparison sort is the slower half now.
- **The loser tree still loses to the heap** from 8 runs up (69 against 29 ns at 512 runs), so its loss on x86 was not an x86 effect. The cause is
  still unmeasured.
- Merging two runs at a time beats both k-way merges at every run count, even at 512 runs (9 passes over the data): a tight two-way kernel is worth more
  than one pass. NEON's network is 1.55 times faster than the branchless scalar merge, with no 64-bit min or max to help it.
- A comparator still beats building keys, except packed keys at 1 M rows with many distinct values (59 against 61).

## Not done

Parallel and external sort (see `cb-external-sort`), an AVX2 or AVX-512 merge (only NEON is written), MSD radix for byte strings, key prefix with a tie-breaker pointer
(DuckDB, Umbra style), a cache-friendly loser tree. See [DB_PERF_M4](../../../docs/cookbook/DB_PERF_M4.md).
