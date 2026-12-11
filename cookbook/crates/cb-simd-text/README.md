# cb-simd-text

SIMD applied to text: a UTF-8 validator, a substring search, and a table of what `-C target-cpu` changes in the code the compiler
writes for ordinary loops. It extends [`cb-simd-intrinsics`](../cb-simd-intrinsics), which shows the kernels and the dispatch table.
This crate uses them on a problem where the answer is not a sum.

## Run it

From the `cookbook/` folder:

```sh
cargo run --release -p cb-simd-text            # the three tables
cargo run --release -p cb-simd-text -- utf8    # one table: utf8, search or target
cargo test --release -p cb-simd-text           # 18 checks
sh crates/cb-simd-text/target_cpu.sh           # the last table under four target-cpu settings (x86-64 only)
```

## What is in it

| File | What it holds |
|---|---|
| `src/utf8.rs` | Four validators: `std`, a branchy decoder, a one-byte-at-a-time model of the table method, and the SSSE3 and NEON versions. The three 16-entry tables, with the error each bit means. |
| `src/search.rs` | Substring search four ways: naive, `str::find`, a rare-byte search, and first-and-last-byte search on SSE2, AVX2 and NEON. |
| `src/portable.rs` | Plain loops (sum, count, saturating add, popcount, fused multiply-add) that the compiler vectorises as far as the target allows. |
| `tests/asm_target_cpu.rs` | Compiles those loops for four targets and checks which instructions appear: `popcnt`, `vfmadd`, `ymm`. |
| `target_cpu.sh` | Builds the demo under `x86-64`, `x86-64-v2`, `x86-64-v3` and `native`, each into its own target directory. |

## How the checks are built

The UTF-8 validators are checked against `std::str::from_utf8` on:

- every one-byte and two-byte input;
- every three-byte input (16.7 million), for the model and `std`;
- every four-byte input made of the 25 bytes where a rule changes;
- a sequence of each length slid over every offset around a 16-byte block edge, with the input ending at every offset after it;
- thousands of random valid strings with one byte corrupted, and random bytes.

Five mutations of the vector code were tried, and each made a test fail in the end: a wrong threshold for the fourth byte, a
wrong shift for the third byte, one table flag removed, the ASCII fast path skipping the unfinished-sequence check, and the
unfinished-sequence limit for the second-to-last byte off by one. The last one first survived, because no test had an `E0`
lead byte at a block edge. The block-edge test now includes the lowest and highest lead byte of each length.

The search functions are checked against the naive scan for every haystack length under 100 and needle length up to 40 on a
two-letter alphabet (which makes first-and-last candidates common), with a needle planted at every offset, and on random English-like text.

## What was not run

The NEON code (validator and search) compiles for `aarch64-apple-darwin` and `aarch64-unknown-linux-gnu`. It was not run: the
environment that wrote the crate is x86-64. Run `cargo test --release -p cb-simd-text` on an Apple M-series Mac to check it, then the
tables.

The numbers come from a shared virtual machine. The same code on the same input ranged by up to 2x between runs for the full
UTF-8 path, so the lesson gives ranges.
