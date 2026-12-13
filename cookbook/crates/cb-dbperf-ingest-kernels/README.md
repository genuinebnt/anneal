# cb-dbperf-ingest-kernels

Bulk load kernels for CSV and JSON lines. Crate 15 of the [database performance chapter](../../../docs/cookbook/DB_PERF_PLAN.md).

| Module | What |
|---|---|
| `index` | the positions of every `,` and `\n` outside a quoted field. A scalar state machine (the oracle), and a 64-byte-block driver that builds three bitmasks per block (quote, comma, newline), takes the running parity of the quote mask by prefix XOR, carries the quote state across blocks, and extracts positions with `trailing_zeros`. Classifiers: portable loop, AVX2, AVX-512BW, and two NEON ones (each 16 bytes folded alone, or all 64 folded together) |
| `json` | the same for JSON lines: `{ } [ ] : ,` and newlines outside strings. A scalar state machine (the oracle) and a block version that finds escaped bytes with a carrying addition, portable or NEON |
| `number` | decimal integers: byte at a time, and eight digits per step with SWAR (a digit check and three multiplications) |
| `columns` | fields cut from the index (`\r\n`, empty fields, a last row without a newline, ragged rows rejected), and `unquote` for `""` |

Checks (`tests/oracle.rs`, 10: seven for CSV; three for JSON lines, which hold the block index against the scalar one on 600 backslash-heavy random texts, on escape runs straddling a block edge, and on a sample line): `prefix_xor` equals a running parity; every index equals the scalar machine on 300 random texts over an alphabet of quotes, commas, newlines, `\r` and letters, with lengths around 0, 64 and 128 so quotes land on block edges;
a quote that opens before a block edge and closes after it hides what is between, at 15 offsets (**mutation checked**: dropping the carry between blocks makes three tests fail); doubled quotes do not end a field;
rows with `\r\n`, empty fields and no final newline are cut correctly and ragged rows are errors; the SWAR parser equals `str::parse::<i64>` on 20,000 random numbers of 1 to 20 digits with signs, and on edge cases (the `i64` limits, leading zeros, spaces, a lone sign);
a generated 3,000-row file with commas, newlines and quotes inside fields parses to the same values through every index.

## Run it

```sh
cargo run --release -p cb-dbperf-ingest-kernels     # about 50 seconds
cargo test --release -p cb-dbperf-ingest-kernels    # 10 checks
```

## What one run showed

The x86 tables first; the Apple M4 Pro run follows them.

4 vCPU x86-64 VM with AVX2 and AVX-512BW. Timings moved 10 to 40 percent between runs.

| Index, GB/s over 8 MiB | scalar | portable loop | AVX2 | AVX-512 |
|---|---|---|---|---|
| 0% of fields quoted | 1.30 | 0.59 | 6.82 | 7.26 |
| 10% | 1.28 | 0.57 | 3.42 | 4.78 |
| 50% | 1.30 | 0.57 | 3.94 | 4.77 |
| 100% | 1.51 | 0.62 | 5.77 | 7.16 |

| Integers, ns per number | std `parse` | byte at a time | SWAR |
|---|---|---|---|
| 2 digits | 4.3 | 5.5 | 12.9 |
| 8 | 9.4 | 11.0 | 7.3 |
| 12 | 9.6 | 13.9 | 13.2 |
| 18 | 12.9 | 20.4 | 13.2 |

| End to end, 400,000 rows, MB/s of CSV | scalar index + `std` parse | best index + SWAR | speedup |
|---|---|---|---|
| 0% quoted | 466 | 685 | 1.47x |
| 30% quoted | 500 | 774 | 1.55x |

Stage split at 0% quoted (ms for 400,000 rows): index 4.1, cut fields 12.1, parse integers 14.8.

- The bitmask index was 5 times faster than the state machine on unquoted text (6.8 GB/s against 1.3) and 3 times at 10 percent quoted. AVX-512 added 7 to 40 percent over AVX2. The speed drops when a few fields are quoted and recovers when all are, which points at the data-dependent branches of the position-extraction loop (one iteration per structural byte, and the number per block changes). That cause was not confirmed with branch counters.
- **Honest negative:** the portable version, a plain loop that builds the three masks, was 2 times slower than the scalar machine (0.59 against 1.30 GB/s). Written as `mask |= (b == x) << i` it did not become vector code. The speed comes from the movemask instruction, not from the bitmask idea.
- **Honest negative:** SWAR parsing did not beat `str::parse`. It won only at 8 digits (7.3 against 9.4 ns), tied at 12 and 18, and lost badly at 2 digits (12.9 against 4.3) because it always pads and parses 24 digits. Short numbers dominate real columns, so `std` is the better default here.
- End to end, the new index plus SWAR made the load 1.5 times faster, not 5 times. Once the index took 4 ms, cutting fields (12) and parsing (15) took 90 percent of the time. The next work is there: fewer passes, fields cut as the index is built, and columns parsed in batches.
- NEON has no `movemask`, so its classifier ANDs each comparison with a bit weight and folds with pairwise adds. It had not run when these x86 numbers were taken.

## On the MacBook Pro (Apple M4 Pro)

Apple M4 Pro (8 performance and 4 efficiency cores), 24 GB, macOS 27.0, rustc 1.98.1. Median of 3 runs; the machine was not quiet
(another process held one core at 100%).

| CSV structural index, GB/s over 8 MiB | scalar | portable loop | NEON, fold per 16 bytes | NEON, one fold per 64 |
|---|---|---|---|---|
| 0% of fields quoted | 1.90 | 2.25 | 4.48 | 7.68 |
| 10% | 1.57 | 2.16 | 3.88 | 6.73 |
| 50% | 1.57 | 1.97 | 3.09 | 5.21 |
| 100% | 1.75 | 2.41 | 5.48 | 10.86 |

| JSON lines structural index, GB/s | scalar | portable loop | NEON |
|---|---|---|---|
| no escapes | 0.85 | 1.19 | 5.52 |
| 10% of comments escaped | 0.84 | 1.18 | 4.98 |
| 50% | 0.84 | 1.16 | 3.86 |

| Integers, ns per number | std `parse` | byte at a time | SWAR |
|---|---|---|---|
| 2 digits | 1.5 | 2.5 | 5.5 |
| 8 | 3.1 | 6.2 | 5.8 |
| 12 | 4.6 | 9.6 | 6.3 |
| 18 | 12.8 | 15.4 | 6.2 |

End to end, 400,000 rows: 770 MB/s with the scalar index and `std` parse against 1,060 with NEON and SWAR at 0% quoted (1.38x), 743 against 1,144 at
30% (1.53x). Stage split at 0% quoted: index 2.1 ms, cut fields 2.5, parse integers 10.1.

- There is no `movemask`, and the cost of doing without depends on how it is done: folding the four registers together once per 64 bytes is 1.7 to 2
  times faster than folding each 16 bytes alone, and passes the AVX-512 figure of the VM (7.3 GB/s) on unquoted text. Different machines, so not a
  claim about the instruction sets.
- JSON lines gain 4.6 to 6.5 times over the state machine; the escape handling costs one addition and a few shifts per block.
- The portable loop is faster than the scalar machine here (it was 2 times slower on x86).
- SWAR beats `std` only at 18 digits. Parsing is now most of the load (10 of about 15 ms).

## Not done

JSON number and string tokens (only the structural index is built), an AVX2 JSON classifier, a UTF-8 check fused into the pass (see `cb-simd-text`), decimal and date parsing, parallel parsing by splitting at newlines outside quotes. See [DB_PERF_M4](../../../docs/cookbook/DB_PERF_M4.md).
