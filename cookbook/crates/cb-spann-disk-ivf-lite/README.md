# cb-spann-disk-ivf-lite

Vector search when the vectors do not fit in RAM. On an SSD the cost of a query is the number of reads it issues and
the 4 KiB blocks they cover, not the number of distances it computes. So this crate counts block reads.

SPANN keeps only the centroids in RAM and stores each centroid's posting list contiguously on the disk, so one read
fetches a whole list. Vectors near the boundary of two cells are stored in both lists, and a query reads more lists
only when it is ambiguous. The crate builds a miniature SPANN on a simulated block device and compares it with a
DiskANN-style graph, where every expanded node costs one block read.

This was once a single 1,010-line example file. It is now a crate, with one module per piece, so you can read one at a
time. The behaviour and the checks are the same as before. `src/lib.rs` keeps the original header: the cost model, the
SPANN design, what is verified, and how to compare pruning honestly.

## Run it

From the `cookbook/` folder:

```sh
cargo run --release -p cb-spann-disk-ivf-lite   # run the three experiments and print their tables
cargo test --release -p cb-spann-disk-ivf-lite  # the same checks in two tests, plus unit tests
```

Every number comes from one seeded generator, so two runs print exactly the same tables. Only the k-means and graph
build times change.

## Reading order

First the data and the disk, then the two indexes.

| File | What it holds |
|---|---|
| `src/data.rs` | A matrix of vectors, three generators of different shape, and the exact top-k. |
| `src/device.rs` | The simulated block device that counts requests and blocks, and the layout model it is checked against. |
| `src/spann.rs` | Balanced k-means, then SPANN-lite: posting lists, closure and RNG replication, query-aware pruning. |
| `src/graph.rs` | The DiskANN-style baseline: a graph, an in-RAM SQ8 copy for navigation, one record per node on the device. |

The experiments have their own folder.

| File | What it holds |
|---|---|
| `src/checks/replication.rs` | Experiment 1: replication at a fixed nprobe, and the closure and RNG rules on a sample. |
| `src/checks/pruning.rs` | Experiment 2: query-aware pruning against fixed nprobe at equal mean blocks read. |
| `src/checks/comparison.rs` | Experiment 3: exactness, device against layout model, packed against aligned, SPANN against the graph. |
| `src/checks/mod.rs` | The table rows the experiments share, and the data sets of experiments 1 and 2. |
| `src/main.rs` | The binary: one generator threaded through the three experiments. |
| `tests/checks.rs` | Experiment 1 on its own, and a replay of the binary's whole run. |

Unit tests sit at the bottom of every module in `src/`.

The modules form a chain: `device` and `data` use nothing else, `spann` and `graph` use both.

## Why the checks live in the library

The page tells readers to `cargo run` the crate and read its tables. So the binary has to run the checks, and the tests
have to run the same ones. Both can only reach the library, so the experiments live in `src/checks/`.

The binary threads one generator through the three experiments, so each experiment's data depends on the ones before
it. The pruning checks assert signs that hold for that exact data, so a test cannot start a fresh generator for
experiment 2 or 3. So there are two tests. The first runs experiment 1 alone: it comes first, so its data is the
binary's. The second replays the binary's whole run, which covers experiments 2 and 3, and pins the block counts the
binary prints.

## What is public

Only what the binary and the tests need: the three experiments in `checks`, and `Rng` with `Rng::new(seed)`, so a test
can thread a generator the way the binary does. The device, the indexes and the data stay `pub(crate)`. The crate
demonstrates the I/O accounting; it is not a vector index library. The unit tests at the bottom of each module show
each piece at work on a small input.
