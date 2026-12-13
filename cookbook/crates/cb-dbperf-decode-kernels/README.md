# cb-dbperf-decode-kernels

Decoding compressed columns at memory speed. Crate 6 of the [database performance chapter](../../../docs/cookbook/DB_PERF_PLAN.md).

| Module | What |
|---|---|
| `horizontal` | Parquet-style bit packing; `unpack_naive` (generic loop) and `unpack_unrolled` (a 32-value block per width, 32 monomorphized widths) |
| `vertical` | 8 interleaved lanes (the FastLanes idea): one shift extracts a value from all lanes; frame-of-reference base added in the same pass. On AArch64 also decoded with hand-written NEON |
| `delta` | stride-1 and stride-8 deltas, and an eight-chain decoder |
| `dict` | a dictionary string column and an equality scan on codes against decoding strings |

Checks: every width 1 to 32 at lengths 0, 1, 31, 32, 33, 100, 1000 and 4,103 (horizontal) and 0 to 4,096 (vertical, including the
tail padding); extreme values (all ones, zero, half); deltas at strides 1, 2 and 8; dictionary scans for present, absent, empty and
unknown strings, one-value and empty columns.

## Run it

```sh
cargo run --release -p cb-dbperf-decode-kernels     # about 60 seconds
cargo test --release -p cb-dbperf-decode-kernels    # 6 checks, 7 on AArch64 (the NEON decode against the scalar one)
```

## What one run showed

The x86 tables first; the Apple M4 Pro run follows them.

4 vCPU x86-64 VM with AVX2; billions of values a second (4 bytes out each), 64 Ki values in cache unless stated. Moves 10 to 30
percent between runs.

| Width | naive | unrolled | vertical |
|---|---|---|---|
| 1 | 1.15 | 4.15 | 5.49 |
| 4 | 1.09 | 1.49 | 2.04 |
| 12 | 0.98 | 0.92 | 1.80 |
| 16 | 1.15 | 3.16 | 2.08 |
| 24 | 0.90 | 0.75 | 1.58 |
| 32 | 1.08 | 3.41 | 3.24 |

- **Honest negative:** unrolling the shifts per width did not help at most widths (7, 12, 20, 24 were equal to or slower than the generic
  loop; the compiler already handles the generic loop well). It helped at widths that line up with the word (1, 16, 32), where the
  compiler turned it into vector code (3 to 4x).
- The interleaved layout was the consistent win: 1.6 to 2.0x at every width in between, with no intrinsics, because the lane loop
  vectorizes whatever the width.
- Out of cache (128 MiB of output) all variants ran at 0.7 to 1.2 G values a second: the output write, not the decode, is the limit,
  and the vertical layout was still 1.2 to 1.6x the others.
- Adding the frame-of-reference base in the same pass instead of a second loop: 1.84 against 1.68 G values a second (10 percent).
- Delta decoding with one dependency chain: 0.43 G values a second. Eight independent chains (stride 8): 1.12 scalar, 1.42 with the
  explicit eight-wide step, 3.3x. The cost is slightly worse compression, since each value is a difference from one 8 positions back.
- Compressed execution: scanning 6-bit codes for one string took 2.8 ms against 6.1 ms decoding 2 M strings, and a value that
  is not in the dictionary took no scan at all. The packed column is 1.4 MiB against 38 MiB of raw strings. The code scan is only
  2x faster here because unpacking the 2 M codes dominates; a comparison on the packed words (SWAR) would remove it.

## On the MacBook Pro (Apple M4 Pro)

Apple M4 Pro (8 performance and 4 efficiency cores), 24 GB, macOS 27.0, rustc 1.98.1. Median of 3 runs; the machine was not quiet
(another process held one core at 100%). Billions of values a second (4 bytes out each).

| Width, 64 Ki values in cache | naive | unrolled | vertical (scalar source) | vertical, hand NEON |
|---|---|---|---|---|
| 1 | 1.33 | 16.2 | 7.4 | 12.4 |
| 4 | 1.33 | 2.9 | 4.1 | 11.4 |
| 7 | 1.25 | 2.0 | 3.5 | 10.0 |
| 12 | 1.39 | 2.2 | 3.4 | 10.0 |
| 16 | 1.43 | 2.9 | 4.6 | 11.8 |
| 24 | 1.58 | 2.0 | 3.2 | 9.5 |
| 32 | 1.33 | 5.6 | 5.1 | 10.3 |

Out of cache (32 Mi values) at width 4 and 12: naive 1.6 and 1.45, vertical 3.9 and 3.6, NEON 12.1 and 10.3. Frame of reference at width 12: 11.5 GB/s in two
passes, 13.7 in one, **40 GB/s with NEON**. Delta: one chain 0.98, eight chains 2.6 (3.8 written eight at a time). Dictionary equality on 2 M strings: 4.3 ms
decoding, 1.1 ms on codes.

- **The expectation that the scalar layout would already match NEON was wrong here.** Hand NEON is 1.7 to 3 times faster than the same layout in plain Rust at
  every width but 1. The assembly says why: on AArch64 the scalar `vertical::unpack` was not vectorized at all (no vector instruction in it, a bounds check on
  every word). It is still about 2.5 times faster than the naive loop, from constant shifts alone. On x86 this page credited the layout's speed to
  vectorization; that assembly was not re-read.
- Unrolled wins at width 1, where the compiler turned it into vector code.
- 8 lanes against NEON's 4 cost nothing: each step is two registers.

## Not done

Intrinsics on x86 (AVX2 `vpsrlvd`, AVX-512) and a comparison with `std::simd` when stable, runtime dispatch, the 1,024-bit
FastLanes layout and its transposition, SWAR equality on packed words, patched frame of reference for outliers, string
compression with a symbol table (FSST), and a 4-lane layout that matches a NEON register. See
[DB_PERF_M4](../../../docs/cookbook/DB_PERF_M4.md).
