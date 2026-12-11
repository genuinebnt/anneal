# cb-scan-kernels-runtime-filters

An analytical query spends most of its time in two places before the interesting work starts: deciding which rows of a column pass a
predicate, and deciding which rows of a big table can possibly match a join. This crate builds both. The first is a family of filter
kernels that produce a **selection vector** (the indexes of the passing rows), culminating in an AVX2 kernel built on a 256-entry compress
table. The second is **runtime filters**: the hash join's small side tells the scan of the big side which blocks and rows to skip.

It builds on `cb-simd-intrinsics` (recipe 444), which covers runtime dispatch and tail handling in general. This recipe is the database
use of the same tools.

## Run it

From the `cookbook/` folder:

```sh
cargo run --release -p cb-scan-kernels-runtime-filters    # timings on your machine, then the runtime-filter table
cargo test --release -p cb-scan-kernels-runtime-filters   # 13 tests: every kernel against a reference, filters against the plain join
```

## Reading order

| File | What it holds |
|---|---|
| `src/kernels.rs` | `branchy`, `branchless`, `avx2` (with `LUT`), bitmap predicates, `sum_where_lt`. |
| `src/rtfilter.rs` | `MinMax`, `Bloom` (blocked), `join_count` with three filter modes and the statistics of what it touched. |
| `tests/kernels.rs` | Every kernel against a reference over many lengths, selectivities and edge values. |
| `tests/runtime_filters.rs` | No false negatives, false-positive rates, equal results in every mode, block skipping. |

## Part 1: from predicate to selection vector

A vectorised engine processes a column a batch at a time. A filter `x < c` does not copy the passing values; it produces a list of row
numbers, and the next operator reads only those rows. Four ways to build that list, all returning the identical vector:

### 1. A branch per row

```rust
for (i, x) in col.iter().enumerate() { if *x < c { out.push(i as u32); } }
```

Simple, and fast when the branch is predictable: nearly all rows fail, or nearly all pass. At 50% the CPU's branch predictor guesses
wrong about half the time, and each wrong guess throws away a pipeline's worth of work, about 15 cycles.

### 2. No branch

```rust
out[k] = i as u32;          // always write the index
k += (*x < c) as usize;     // move forward only if the row passed
```

Every row does the same work, so the speed does not depend on the data. A failing row's write is overwritten by the next row's.

### 3. Eight rows at a time

AVX2 compares 8 `i32` lanes in one instruction, and `movemask` turns the result into 8 bits. Then comes the part that makes it work: those 8
bits say which lanes passed, but the output must hold only the passing row numbers, packed together. A 256-entry table does that:
`LUT[mask]` lists the lane numbers of the set bits packed to the front.

```text
 rows 40..47:   x < c ?     1 0 1 1 0 0 0 1        mask bits (lane 0 is the lowest bit)
 mask = 0b1000_1101 = 141
 LUT[141]  = [0, 2, 3, 7, 0, 0, 0, 0]               the passing lanes, packed
 row ids   = [40,41,42,43,44,45,46,47]   permute by LUT[141]   →   [40, 42, 43, 47, 40, 40, 40, 40]
 store all 8 lanes at the output position; advance the position by popcount(mask) = 4
```

The four trailing lanes are junk, and are overwritten by the next store, because the position advanced only by 4. That is why the kernel
reserves 8 spare slots at the end of the output. A test (`the_compress_table_lists_exactly_the_set_lanes_in_order`) checks all 256 table rows.

The kernel is `unsafe` in two ways, both documented: the intrinsics need AVX2 (`avx2()` checks `is_x86_feature_detected!` first and falls
back to the branch-free kernel), and the store writes past the logical end of the vector.

### 4. Bitmaps

`bitmap_lt` writes one bit per row. Two predicates combine with one `AND` per 64 rows (`bitmap_and`), `bitmap_count` is a popcount, and
`bitmap_to_sel` visits only the set bits with `trailing_zeros` and `w &= w - 1`. A bitmap is the right form for `a < 3 AND b < 7`; a
selection vector is the right form when the next operator reads rows by index.

### Measured here

`main.rs` prints this table. These numbers are from the machine that built this crate (a 2.3 GHz Xeon with AVX2, 1M `i32` in cache):

```text
 selectivity   branchy  branchless     avx2   sum-fused      (ns per row)
         1%      0.39        0.94     0.24        0.22
        10%      1.29        0.92     0.25        0.21
        50%      3.63        0.94     0.30        0.23
        90%      1.35        0.80     0.32        0.21
        99%      0.68        0.74     0.35        0.24
```

Read it as the three effects it shows. At 1% the branchy loop beats the branch-free one, because the branch is almost always right and
the branch-free kernel does a write per row regardless. At 50% the branchy loop is about 9 times slower than at 1% and nearly 4 times slower than branch-free:
the misprediction cost. The AVX2 kernel is flat near 0.25 to 0.35 ns per row at every selectivity, and the fused `sum(x) where x < c`, which never builds
a vector at all, is faster still. Your numbers will differ; the shape should not.

## Part 2: runtime filters

A hash join `fact JOIN dim ON fact.key = dim.key` builds a hash table on the small side, then scans the big side and looks each row up. If
`dim` has 500 rows and `fact` has 4 million, almost every lookup misses. The scan has no way to know that, unless the build side tells it.
The build side knows two things the moment it is built.

### The key range (min/max)

If the dimension's keys all lie in `[400000, 420000]`, then any block of the fact table whose own min and max fall outside that range
cannot contain a match. Column files store each block's min and max (a zone map, as in `cb-parquet-arrow-format` and the column-store recipe), so the
scan skips the block **without reading its rows**. This only works when the column is clustered: a fact table loaded in key or date order has narrow blocks;
a randomly ordered one has blocks that each span the whole range.

### A Bloom filter

Inside the surviving range most rows still miss, because 500 keys occupy a small part of a range of 20,000. A Bloom filter holds every build key in about
12 bits each, and answers "definitely not present" or "maybe". It never says "no" for a key it holds, so it can only remove rows that could not have matched. This
one is **blocked**: a key hashes to one 64-bit block and sets 4 bits in it, so a probe is one memory access and one compare instead of four scattered ones.

```text
 h = mix(key);   block = (h >> 32) * n_blocks >> 32;   mask = 4 bits taken from h's low 24 bits
 insert:  blocks[block] |= mask
 probe:   blocks[block] & mask == mask
```

The cost of blocking is a slightly higher false-positive rate than a classic Bloom filter of the same size.

### Worked example: the measurements

A 500-key dimension against a 4,000,000-row fact column sorted by key (from `main.rs`):

```text
 filter                    blocks   rows read  bloom said no  hash probes  matches
 none                   0 skipped     4000000              0      4000000      995    25.4 ms
 min/max (zone map)  3867 skipped       40960              0        40960      995     4.9 ms
 min/max + Bloom     3867 skipped       40960          39422         1538      995     3.9 ms
```

All three return 995 matches. The zone map reads 1% of the column. Of the 40,960 rows that remain, the Bloom filter rejects 39,422 and
passes 1,538, of which 995 are real matches and the other 543 are false positives that the hash table then rejects. That is a false-positive rate
of about 1.4% on rows that don't match, consistent with the measured table below. The time includes computing each block's min and max by
scanning it, which a real column file would have precomputed, so the true saving is larger.

The false-positive rate by size, measured by `the_false_positive_rate_falls_as_the_filter_grows` on 20,000 keys against 50,000 absent keys:

```text
 bits per key    4       8       12      16      24
 false positives 17.4%   3.4%    1.2%    0.5%    0.18%
```

Each doubling of the filter roughly divides the rate by 3 to 5 in this range. The choice is a trade: a larger filter costs memory and cache misses
to probe; a smaller one lets more rows through to the expensive hash lookup.

### When runtime filters do not help

The test `an_unclustered_column_gets_no_help_from_min_max_but_still_from_bloom` shows the other side. If the fact column is in random order,
every block spans the whole key range, so the zone map skips nothing (`blocks_skipped == 0`). The Bloom filter still removes most probes. If the
dimension is not selective, say it holds half the fact table's keys, neither filter removes much, and building them is wasted work. Engines decide
by estimated selectivity (Spark, Impala and Trino all apply a rule of this kind).

## Asides

**Why the filter can never change a result.** A runtime filter may only remove rows that the join would have rejected. The Bloom filter has no
false negatives, and the min/max check is conservative at the boundary (`lo <= max && hi >= min`, inclusive; a test pins the edge case where a block
touches the range only at one key). Every test that compares the three modes requires identical match counts.

**Why the table is generated at compile time.** `LUT` is built by a `const fn` loop, so there is no start-up cost and no `OnceLock`. The array is 8 KB, which fits in L1
beside the data.

**Why AVX2 compares with `cmpgt`.** AVX2 has signed greater-than and equal but no less-than. `x < c` is computed as `c > x`. The extreme-value test (`i32::MIN`, `i32::MAX`)
guards the signedness.

**Why the sum widens before it adds.** Adding 8 lanes of values near two billion in 32 bits overflows after one step. The fused sum widens each half to 64 bits first.

**Dispatch.** `avx2()` checks the CPU at run time, so one binary runs on machines without AVX2. On other architectures (aarch64) it falls to the
branch-free kernel; a NEON version would use a different compress technique, because NEON has no `movemask` or lane permute table of this form.

## Real systems, mapped

| Idea here | In real systems |
|---|---|
| Selection vector between operators | DuckDB's `SelectionVector`, Velox's `SelectivityVector`, Arrow compute's `filter` and `take`. |
| Branch-free and SIMD filter kernels | ClickHouse and Velox use the mask-and-compress approach; AVX-512 has a native compress instruction (`vpcompressd`) that replaces the table. |
| Min/max zone maps | Parquet row-group statistics, Snowflake micro-partition pruning, ClickHouse granule indexes. |
| Bloom runtime filter pushed into a scan | Spark's runtime filters, Impala's runtime filters, Trino's dynamic filtering, and DuckDB's join filter pushdown. |
| Blocked Bloom filter | Impala and Parquet's split-block Bloom filters use blocks sized to a cache line or SIMD register. |
| Deciding by selectivity | The optimiser only builds a runtime filter when the build side is estimated to be small and selective. |

The right column is from memory of those systems and was not checked against their sources here.

## Break it yourself

Make each change, run `cargo test --release -p cb-scan-kernels-runtime-filters`, and see what fails. I made each and saw the failure listed.

| Change | Where | What fails |
|---|---|---|
| Compare the wrong way round: `_mm256_cmpgt_epi32(v, cv)` | `avx2_impl` | The selection-vector, extreme-value and misaligned tests. |
| Do not advance the row ids per chunk: delete `idx = _mm256_add_epi32(idx, step);` | `avx2_impl` | The selection-vector and misaligned tests (every chunk reports rows 0 to 7). |
| Set only three bits per key in the Bloom filter | `Bloom::locate` | The bloom-versus-probes test: too many rows get through. |
| Make the range check strict: `lo < self.max && hi > self.min` | `MinMax::overlaps` | `a_block_that_only_touches_the_edge...`: a real match is lost. |

## Questions you should now be able to answer

1. What is a selection vector, and why not copy the passing values?
2. Why does a branchy filter slow down at 50% selectivity and speed up again at 99%?
3. Walk through the AVX2 kernel for the mask `0b1000_1101`: what does the table give, what is stored, how far does the position advance?
4. Why must the output have 8 spare slots?
5. Why can a Bloom filter be used to skip rows but not to find matches?
6. Why does a min/max runtime filter work on a sorted fact column and not on a shuffled one?
7. A dimension filter keeps 40% of the dimension's keys. Is a runtime filter worth building? What would you measure?
8. Why is a blocked Bloom filter faster to probe than a classic one, and what does it cost?
9. Why does `sum(x) where x < c` not need a selection vector?

## What this does not do

- Multi-column predicates, other types (`i64`, strings, floats), `between` ranges, or NULL handling (a validity bitmap would be ANDed in).
- AVX-512 (`vpcompressd`), NEON, or any non-x86 SIMD; those architectures use the branch-free kernel.
- Selectivity-driven kernel choice: `best()` always uses AVX2 when present, although the branchy loop wins at 1%.
- Parallelism: one thread, one column.
- A real file: a block's min and max are computed by reading the block, instead of being read from a stored zone map.
- Other runtime filters: IN-lists for very small build sides, and cuckoo or xor filters (smaller than Bloom at the same error rate, slower to build).
