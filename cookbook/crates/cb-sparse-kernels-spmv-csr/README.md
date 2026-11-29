# cb-sparse-kernels-spmv-csr

Sparse matrix kernels. A sparse matrix stores only its non-zeros, so multiplying it by a vector (SpMV) does two flops
per stored value but reads 12 to 16 bytes for it. SpMV is memory-bound, and the whole game is the layout, the gathers
on x, and the balance between threads.

The crate builds five formats (COO, CSR, CSC, ELL and SELL-C-sigma), two parallel SpMVs (equal rows per thread, and
merge-path), sparse matrix times sparse matrix (SpGEMM), a triangular solve with level scheduling (SpTRSV), and
reverse Cuthill-McKee (RCM) reordering. Every value is an `i64`, so every comparison with the dense oracle is exact.

This was once a single 1,040-line example file. It is now a crate, with one module per format or kernel, so you can
read one at a time. The behaviour and the checks are the same as before. `src/lib.rs` keeps the original header: why
SpMV is memory-bound, what each format does, and what to try next.

## Run it

From the `cookbook/` folder:

```sh
cargo run --release -p cb-sparse-kernels-spmv-csr   # run every check, then the two timed demos
cargo test --release -p cb-sparse-kernels-spmv-csr  # the same checks, one test each, plus unit tests
```

The inputs come from one seeded generator, so the counts and bandwidths it prints are the same on every run. The
timings depend on your machine.

## Reading order

First the formats, then the kernels built on them.

| File | What it holds |
|---|---|
| `src/coo.rs` | The dense oracle (`Dense`, `dense_mv`, `dense_mm`) and COO triples, duplicates summed. |
| `src/csr.rs` | CSR: built from COO, row dot products, transpose, permutation and bandwidth. |
| `src/csc_ell.rs` | CSC, the transpose, whose SpMV scatters into y; and ELL, every row padded to the longest. |
| `src/sell.rs` | SELL-C-sigma: rows sorted in windows of sigma, chunks of C rows padded to their own longest row. |
| `src/parallel.rs` | Row-parallel SpMV, and merge-path SpMV with its diagonal search. |
| `src/spgemm.rs` | Gustavson SpGEMM: row by row, with a dense accumulator and a marker array. |
| `src/sptrsv.rs` | The unit lower-triangular solve: serial, and level-scheduled over independent rows. |
| `src/rcm.rs` | Reverse Cuthill-McKee, a reordering that shrinks the bandwidth. |

The checks have their own folder.

| File | What it holds |
|---|---|
| `src/checks/generators.rs` | Random vectors, unit lower-triangular matrices, permutations, banded matrices and the path graph. |
| `src/checks/mod.rs` | The checks: 1,000 random matrices against the dense oracle, the merge-path partition, SpTRSV and RCM. |
| `src/checks/demos.rs` | The timed demos: a uniform random matrix, and a skewed one with a single dense row. |
| `src/main.rs` | The binary: one generator threaded through every check and demo. |
| `tests/checks.rs` | One test for each check, and one that replays the binary's run and pins the numbers it prints. |

Unit tests sit at the bottom of `csr.rs`, `sell.rs`, `parallel.rs`, `sptrsv.rs` and `rcm.rs`.

The modules form a chain. Everything builds on `coo` and `csr`; the other formats and the kernels use only those two.

## Why the checks live in the library

The page tells readers to `cargo run` the crate and read what it prints. So the binary has to run the checks, and the
tests have to run the same ones. Both can only reach the library, so the checks live in `src/checks/`.

The binary threads one generator through all of them, so each check sees the stream the one before it left. A test
that started a fresh generator for every check would check other inputs. So `tests/checks.rs` has both: one test
per check, each from a fresh generator, and one test that runs them in the binary's order and pins the SpTRSV
levels, the RCM bandwidths and the storage counts the binary prints.

## What is public

Only what the binary and the tests need: `checks`, and `Rng` with `Rng::new(seed)`, so a test can thread a generator
the way the binary does. The formats and kernels stay `pub(crate)`. The crate compares layouts and kernels; it is
not a sparse matrix library. The unit tests at the bottom of each module show each one at work on a small matrix.
