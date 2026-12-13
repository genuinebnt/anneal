# cb-vector-distance-kernels-simd

The inner loop of every vector index: squared L2, dot product, cosine and Hamming distance. Each kernel is written
several ways, from one plain accumulator to AVX2 and NEON intrinsics, and every one is checked against an f64
oracle within a proven error bound. Then the storage formats (f16, bf16, i8), two batch layouts, early abandon, and
why the order of a float sum changes its answer.

This was once a single 1,222-line example file. It is now a crate, with one module for each kind of kernel, so you
can read one at a time. The behaviour and the checks are the same as before. `src/lib.rs` keeps the original header:
the five variants, the storage formats, the norm trick, batching, early abandon and accuracy.

## Run it

From the `cookbook/` folder:

```sh
cargo run --release -p cb-vector-distance-kernels-simd   # run every check, then print the benchmark table
cargo test --release -p cb-vector-distance-kernels-simd  # the same checks, one test each, plus unit tests
```

The check lines are the same on every run. The benchmark's GFLOP/s and GB/s columns are timings, so they change.

## Reading order

Start with the plainest kernel and work towards the intrinsics.

| File | What it holds |
|---|---|
| `src/portable.rs` | Safe kernels: one accumulator, four accumulators, and `chunks_exact` lanes; Hamming per byte and per word. |
| `src/arm.rs` | aarch64: NEON intrinsics with four 4-lane FMA accumulators, and a NEON popcount. |
| `src/x86.rs` | x86_64: AVX2 and FMA intrinsics, picked at run time, and a POPCNT Hamming kernel. |
| `src/dispatch.rs` | The table of `fn` pointers, picked once; negative inner product, cosine, and L2 through norms. |
| `src/storage.rs` | f16 and bf16 converters and dot products; i8 codes with a scale, and their exact integer dot. |
| `src/batch.rs` | One query against a matrix, row-major and blocked; early abandon; naive, lane and Kahan sums. |
| `src/bench.rs` | The printed benchmark. It is never asserted. |

Only one of `arm.rs` and `x86.rs` is compiled: `lib.rs` gates each module on `target_arch`. The other one is still
checked when you build for that target (`cargo check --target x86_64-unknown-linux-gnu`).

The checks have their own folder.

| File | What it holds |
|---|---|
| `src/checks/support.rs` | f64 oracles, the kinds of test vector, and `assert_close`. |
| `src/checks/float.rs` | The f32 kernels on 2000 random pairs, and the Hamming kernels on 2000 byte strings. |
| `src/checks/storage.rs` | Every f16 bit pattern, nearest rounding, bf16 error, and the f16, bf16 and i8 dot products. |
| `src/checks/batch.rs` | The norm trick's cancellation, batch layouts, early abandon, and summation order. |
| `src/checks/mod.rs` | The list of checks the binary and the tests call. |
| `src/main.rs` | The binary: prints the variants, runs the checks in order, then the benchmark. |
| `tests/checks.rs` | One test for each check. |

Unit tests sit at the bottom of the module they test: every variant agrees exactly on small integers, known f16 and
bf16 bit patterns, and the blocked layout with a partial last block.

The modules form a chain: each uses only modules before it in the reading order.

## Why the checks live in the library

The page tells readers to `cargo run` the recipe and read its report. So the binary has to run the checks, and the
tests have to run the same ones. Both can only reach the library, so the checks live in `src/checks/`. The benchmark
lives in the library too, because it times the private kernels. `./study.sh --blank` keeps `src/bench.rs` (it is in
`study_keep`), so a blanked copy still prints its table once your kernels work.

## What is public

Only what the binary and the tests need: `checks`, `bench`, and two names for the report, `variant_names` and
`best_name`. The kernels stay `pub(crate)`. The unit tests show each kernel at work on small cases.
