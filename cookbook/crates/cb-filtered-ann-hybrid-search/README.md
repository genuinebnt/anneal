# cb-filtered-ann-hybrid-search

Two things a vector database has to do beyond plain nearest-neighbour search.

**Part 1, filtered ANN.** Real queries carry a predicate, such as `cat = 7 AND price BETWEEN 20 AND 80`. There are three
plans. Pre-filter resolves the predicate with attribute indexes and scans the matches. Post-filter searches the graph
and drops the rows that do not match. In-filter searches the graph but keeps only matching rows, while still walking
through the others. A planner picks one per query, from a cost table calibrated on training queries.

**Part 2, hybrid search.** A BM25 inverted index and an exact vector retriever run on the same synthetic corpus. Each
one fails on different queries, so fusing their rankings wins. The crate fuses them two ways, with reciprocal rank
fusion (RRF) and with weighted normalised scores, and scores both with nDCG@10 and recall@50.

This was once a single 1,040-line example file. It is now a crate, with one module per piece, so you can read one at a
time. The behaviour and the checks are the same as before. `src/lib.rs` keeps the original header: how each plan
works, what the planner does and does not guarantee, and what to try next.

## Run it

From the `cookbook/` folder:

```sh
cargo run --release -p cb-filtered-ann-hybrid-search   # run both parts and print their tables
cargo test --release -p cb-filtered-ann-hybrid-search  # the same checks, one test per part, plus unit tests
```

Every number comes from seeded data and queries, so two runs print exactly the same tables. Only the graph build time
changes.

## Reading order

Part 1 first, then part 2.

| File | What it holds |
|---|---|
| `src/collection.rs` | Vectors with a category, a cluster and a price; the `Filter` predicates; the attribute indexes. |
| `src/graph.rs` | The proximity graph, the search that keeps only matching nodes, and the per-label entry points. |
| `src/planner.rs` | The three plans behind `Engine`, and the `Planner` with its calibrated cost table. |
| `src/bm25.rs` | The BM25 inverted index, and a naive per-document oracle. |
| `src/fusion.rs` | Reciprocal rank fusion, weighted min-max fusion, and nDCG@k. |

The checks have their own folder.

| File | What it holds |
|---|---|
| `src/checks/filtered.rs` | Part 1: in-filter against brute force, the cost table, and the planner on held-out queries. |
| `src/checks/corpus.rs` | The synthetic corpus for part 2: words, entities and vectors. |
| `src/checks/hybrid.rs` | Part 2: BM25 against its oracle, the RRF properties, and the fusion table. |
| `src/main.rs` | The binary: runs both parts. |
| `tests/checks.rs` | One test for each part. |

Unit tests sit at the bottom of every module in `src/`.

The modules form a chain: `graph` uses `collection`, and `planner` uses both. Part 2's `bm25` and `fusion` use nothing
from part 1.

## Why the checks live in the library

The page tells readers to `cargo run` the crate and read its tables. So the binary has to run the checks, and the tests
have to run the same ones. Both can only reach the library, so the checks live in `src/checks/`. Each part seeds its own
generator, so a test runs exactly what the binary runs.

## What is public

Only `checks`, with `part_filtered` and `part_hybrid`. The indexes, the graph and the planner stay `pub(crate)`. The
crate compares plans and fusion methods; it is not a search library. The unit tests at the bottom of each module show
each piece at work on a small input.
