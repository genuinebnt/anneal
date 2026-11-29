# cb-simd-intrinsics

Ten small kernels, each written four ways. The kernels sum bytes, words and floats, take a dot product and a max, find
and count a byte, measure an ASCII prefix (and so validate UTF-8), count bits and add two "images" with saturation.

The four ways are `scalar` (the obviously-correct reference), `portable` (plain Rust that LLVM auto-vectorises),
`neon` (AArch64) and `sse2` / `avx2` (x86_64, AVX2 chosen at run time). Every variant is tested against `scalar`, then
timed in GB/s.

This was once a single 1,280-line example file. It is now a crate, with one module per variant, so you can read one
instruction set at a time. The behaviour and the checks are the same as before. `src/lib.rs` keeps the original
header: the pattern every kernel follows, the honest benchmark result and the footguns.

## Run it

From the `cookbook/` folder:

```sh
cargo run --release -p cb-simd-intrinsics   # run every check, then print the GB/s table
cargo test --release -p cb-simd-intrinsics  # the same checks, one test each, plus unit tests
```

The checks use seeded inputs, so the counts they print are the same on every run. The GB/s numbers depend on your
machine.

## Reading order

Start with the reference, then the variant your CPU runs, then the table that picks one.

| File | What it holds |
|---|---|
| `src/scalar.rs` | The reference: one obvious loop per kernel. |
| `src/portable.rs` | Plain Rust over fixed-size blocks, shaped so LLVM vectorises it. |
| `src/neon.rs` | AArch64 NEON intrinsics, and the movemask emulation `nibble_mask`. |
| `src/sse2.rs` | x86_64 SSE2, the baseline every x86_64 CPU has. |
| `src/avx2.rs` | x86_64 AVX2 and FMA, only called after `is_x86_feature_detected!`. |
| `src/dispatch.rs` | The `Kernels` table of `fn` pointers, `variants()` and the `OnceLock` choice in `best()`. |
| `src/utf8.rs` | UTF-8 validation: the SIMD `ascii_prefix` skips ASCII, a scalar decoder checks the rest. |

The checks and the benchmark have their own files.

| File | What it holds |
|---|---|
| `src/checks.rs` | Every variant against scalar on random, boundary and planted inputs, and UTF-8 against `std`. |
| `src/bench.rs` | The GB/s table. Each row also asserts that every variant returns the same result. |
| `src/main.rs` | The binary: CPU features, a tiny demo, the checks, then the benchmark. |
| `tests/checks.rs` | One test for the checks and one for the benchmark's agreement asserts. |
| `tests/api.rs` | The public API, used the way a reader would. |

Unit tests sit at the bottom of `scalar.rs`, `portable.rs`, `utf8.rs` and `dispatch.rs`.

## Target-specific code

Only one intrinsics family compiles on a given machine. `lib.rs` declares `neon` under
`#[cfg(target_arch = "aarch64")]`, and `sse2` and `avx2` under `#[cfg(target_arch = "x86_64")]`. `dispatch.rs` builds
their tables under the same `cfg`s. On any other architecture you still get `scalar` and `portable`, and every check
still runs.

The intrinsics modules call `super::scalar` for the tail of each slice, so the scalar loop is the fallback both for the
last few bytes and for whole CPUs without SIMD.

## What is public

Only what the binary and the tests need:

- `Kernels`, `variants()` and `best()`: the table and how to pick one. Its fields are public on purpose: a table of
  plain `fn` pointers is the whole interface, and you call a kernel as `(best().find_byte)(haystack, b'X')`.
- `validate_utf8`, which takes a table.
- `nibble_mask` on AArch64, because the binary demonstrates it.
- `checks` and `bench`, which the binary and the tests run.

The kernel modules stay private. You reach their functions only through a table, which is the point: the table is
built after the CPU check, so you never call an AVX2 function on a CPU without AVX2.
