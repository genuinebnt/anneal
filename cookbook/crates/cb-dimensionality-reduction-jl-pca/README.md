# cb-dimensionality-reduction-jl-pca

Ways to shrink vectors before you search them. Random projections come with the Johnson-Lindenstrauss guarantee
and never look at the data. PCA looks at the data and is the best linear reduction for it. Then three uses of PCA in
vector search: whitening, a rotation before product quantisation, and Matryoshka-style prefixes.

This was once a single 1,142-line example file. It is now a crate, with one module for each tool and one check file
for each part of the header, so you can read one at a time. The behaviour and the checks are the same as before.
`src/lib.rs` keeps the original header: the JL bound and its three constructions, PCA, whitening, the OPQ-style
rotation, prefixes, and what is verified.

## Run it

From the `cookbook/` folder:

```sh
cargo run --release -p cb-dimensionality-reduction-jl-pca   # run every check and print the tables
cargo test --release -p cb-dimensionality-reduction-jl-pca  # the same checks as tests, plus unit tests
```

Every number comes from one seeded generator, so two runs print exactly the same tables.

## Reading order

Read the modules in the order of the header.

| File | What it holds |
|---|---|
| `src/linalg.rs` | Dot products and distances, linear maps as lists of rows, random orthonormal rows, exact top-k and recall. |
| `src/projection.rs` | The Walsh-Hadamard butterfly, the `Projection` trait, Gaussian, sparse and SRHT maps, the JL bound. |
| `src/pca.rs` | Mean, covariance, cyclic Jacobi, power iteration with deflation, the fitted `Pca`, reconstruction error. |
| `src/pq.rs` | A tiny product quantiser with k-means++ codebooks, eigenvalue allocation, and `eval_pq`. |

The checks have their own folder, one file per part of the header.

| File | What it holds |
|---|---|
| `src/checks/projections.rs` | The butterfly against its matrix, the JL trials at three values of k, the norm-ratio variance. |
| `src/checks/pca.rs` | PCA's identities for every k, power iteration against Jacobi, and whitening. |
| `src/checks/pq.rs` | PQ after four rotations: raw, PCA sorted, random, and eigenvalue allocation. |
| `src/checks/prefixes.rs` | Prefix recall, a shortlist with rerank, and the exact early-abandon scan. |
| `src/checks/mod.rs` | The anisotropic test data, and `run`: every part in the order of the old file, from one generator. |
| `src/main.rs` | The binary: calls `run`. |
| `tests/checks.rs` | The binary's run with a few of its numbers pinned, then each part on its own. |

Unit tests sit at the bottom of the module they test: Jacobi on a 2 by 2 matrix with known eigenpairs, PCA of
points on a line, every projection being linear, and eigenvalue allocation balancing its blocks.

The modules form a chain: each uses only modules before it in the reading order.

## Why the checks live in the library

The page tells readers to `cargo run` the recipe and read its tables. So the binary has to run the checks, and the
tests have to run the same ones. Both can only reach the library, so the checks live in `src/checks/`.

The binary threads one generator through every part, so each part's data depends on the parts before it. The first
test in `tests/checks.rs` runs that exact sequence and pins a few printed numbers: the JL bound, the one-hot draws
that plain sampling lost, whitened recall, the PQ table, and how much of the data the early-abandon scan read. The
other tests start each part from a fresh generator, and pass too.

## What is public

`checks` (each part, `run`, and the `Summary` and `Reduction` they return) and `Rng`, so the tests can seed a part.
The projections, PCA and PQ stay `pub(crate)`.
