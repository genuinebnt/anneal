# cb-ann-evaluation-harness

How to benchmark an approximate nearest-neighbour index honestly. Three recall definitions, a Pareto frontier
instead of one hand-picked setting, tail latency, and the numbers that say how hard a dataset is: relative
contrast, local intrinsic dimensionality and hubness. Three indexes sit behind one trait (brute force, IVF-lite
and HNSW-lite), and the harness sweeps each one's query-time knob.

This was once a single 1,171-line example file. It is now a crate, with one module for each part of a benchmark,
so you can read one at a time. The behaviour and the checks are the same as before. `src/lib.rs` keeps the
original header: the question a benchmark must answer, the recall definitions, the method, and dataset difficulty.

## Run it

From the `cookbook/` folder:

```sh
cargo run --release -p cb-ann-evaluation-harness   # run every check and experiment, print the tables
cargo test --release -p cb-ann-evaluation-harness  # the same checks as tests, plus unit tests
```

Every dataset, build and query comes from one seeded generator, so the recall and cost columns are the same on
every run. The columns marked `*` (build time, QPS, latency percentiles) are wall-clock numbers and change.

## Reading order

Read the modules in the order a benchmark is built.

| File | What it holds |
|---|---|
| `src/data.rs` | The matrix type, three seeded generators, squared L2 and the exact top-k. |
| `src/metrics.rs` | Id recall, distance-threshold recall, the approximation ratio, percentiles, the Pareto frontier. |
| `src/index.rs` | The `AnnIndex` trait, brute force, and IVF-lite (k-means cells, probe the nearest few). |
| `src/hnsw.rs` | HNSW-lite: layered links, greedy descent, a best-first search at layer 0. |
| `src/harness.rs` | Run the queries, score them with recomputed distances, sweep the efforts, print the table. |
| `src/difficulty.rs` | Relative contrast, the spread of distances, LID by maximum likelihood, and hubness. |

The checks and the experiments have their own folder.

| File | What it holds |
|---|---|
| `src/checks/instruments.rs` | The metrics on hand-computed cases, 2000 metamorphic trials, ties, 3000 Pareto trials. |
| `src/checks/datasets.rs` | Three datasets swept over the three indexes, and the cost of reaching recall 0.95. |
| `src/checks/difficulty.rs` | Uniform data as the dimension grows, LID on manifolds, out-of-distribution queries. |
| `src/checks/mod.rs` | `run`: every check in the order of the old file, from one generator. |
| `src/main.rs` | The binary: calls `run`. |
| `tests/checks.rs` | The binary's run with a few of its numbers pinned, then each check on its own. |

Unit tests sit at the bottom of the module they test: ties in the exact top-k, a dominated point leaving the
frontier, IVF at full probe matching brute force, and every stored vector finding itself in the HNSW graph.

The modules form a chain: each uses only modules before it in the reading order.

## Why the checks live in the library

The page tells readers to `cargo run` the harness and read its tables. So the binary has to run the checks, and
the tests have to run the same ones. Both can only reach the library, so the checks live in `src/checks/`.

The binary threads one generator through every check, so each check's data depends on the checks before it. The
first test in `tests/checks.rs` runs that exact sequence and pins a few printed numbers: the ties recall, the LID
and cost table, and the out-of-distribution recall. The other tests start each check from a fresh generator. They
pass too, which shows the claims hold beyond one lucky run.

## What is public

`checks` (each check, `run`, and the `Summary` and `DatasetResult` it returns) and `Rng`, so the tests can seed a
check. The indexes and metrics stay `pub(crate)`. To add an index, implement `AnnIndex` in `src/index.rs`'s style
and push it in `run_dataset`: the harness needs no other change.
