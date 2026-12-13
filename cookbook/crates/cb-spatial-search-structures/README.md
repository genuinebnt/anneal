# cb-spatial-search-structures

Six indexes that answer "what is near this?" without scanning everything: a k-d tree, a quadtree, an STR R-tree, a
grid hash, a BK-tree and a VP-tree.

Every one is checked against a brute-force scan on seeded random data. For all but the grid, each query also counts
its work (nodes visited or distances computed). So the speed-up is a number in the report, not a claim. The k-d tree
section also shows the curse of dimensionality: in 2-D a query touches 0.1% of the points, in 20-D almost all of them.

This was once a single 1,100-line example file. It is now a crate with one module per index, so you can read one
structure at a time. The behaviour and the checks are the same as before. `src/lib.rs` keeps the original header,
including which index suits which workload and the limits of these teaching versions.

## Run it

From the `cookbook/` folder:

```sh
cargo run --release -p cb-spatial-search-structures   # build every index, check it, print the work per query
cargo test --release -p cb-spatial-search-structures  # the same checks, one test each, plus unit tests
```

`check.sh` runs the tests a second time with overflow checks on. The grid's edge case (a query at 1e300, whose cell
number is the largest `i64`) only fails that way if the neighbour search forgets to use `checked_add`.

## Reading order

Read the indexes in the header's order. Each one stands alone, so you can also jump to the one you need.

| File | What it holds |
|---|---|
| `src/lib.rs` | The header, the module list and the public API. |
| `src/rng.rs` | The seeded generator. The VP-tree picks its vantage points with it. |
| `src/metrics.rs` | The two distances: squared Euclidean (`dist2`) and Levenshtein edit distance. |
| `src/kdtree.rs` | Section 1. Median splits in one index array; nearest, k-nearest and box queries with pruning. |
| `src/quadtree.rs` | Section 2. Four quadrants per split, a capacity and a depth limit; range and nearest queries. |
| `src/rtree.rs` | Section 3. `Rect`, and an R-tree packed with Sort-Tile-Recursive; window queries. |
| `src/grid.rs` | Section 4. A hash of cells the size of the query radius; a query reads 3x3 cells. |
| `src/bktree.rs` | Section 5. Children keyed by edit distance; the triangle inequality prunes the search. |
| `src/vptree.rs` | Section 6. Split by distance to a vantage point; works for any metric. |

Then the checks.

| File | What it holds |
|---|---|
| `src/checks/mod.rs` | The list of checks, `run` (which the binary calls) and the workload table. |
| `src/checks/kdtree.rs` | The k-d tree against brute force in 2, 5, 10 and 20 dimensions. |
| `src/checks/planar.rs` | The quadtree on clustered points, the R-tree on small rectangles, the grid hash. |
| `src/checks/metric.rs` | Random words, the BK-tree on them, the VP-tree on 8-D clusters and on the words. |
| `src/checks/edges.rs` | Empty indexes, k = 0, a point outside the quadtree, fan-out 1, a query far outside the grid. |
| `src/main.rs` | The binary: runs the checks in order and prints their lines. |
| `tests/checks.rs` | One test for each check, and one that pins the work counts the binary prints. |
| `tests/api.rs` | The public API, used the way a reader would use it. |

Unit tests sit at the bottom of the module they test.

The indexes use nothing from each other. The k-d tree and the checks use `dist2`, the BK-tree uses `levenshtein`, and
the VP-tree takes its distance as a closure, so the same code runs on vectors and on strings.

## Why the checks live in the library

The page tells readers to `cargo run` the recipe and read the work counts. So the binary has to run the checks, and
the tests have to run the same ones. Both can only reach the library, so the checks live in `src/checks/`. Each
returns the lines it reports, and the binary prints them.

The binary threads one seeded generator through every section, and the counts depend on it. A test that starts each
check from the seed builds different data. So `tests/checks.rs` also runs the binary's exact sequence and checks the
counts it prints.

## What is public

- The six indexes, `KdTree`, `Quadtree`, `RTree`, `Grid`, `BkTree` and `VpTree`, with their constructors and
  queries. Each query returns its answer and the work it did.
- `Rect` with `new` and `intersects`, `Q_CAP` (how many points a quadtree leaf holds), `dist2` and `levenshtein`.
- `Rng`, because `VpTree::build` takes one to pick its vantage points.
- `checks`, which the binary and the tests need.

The node types, the quadtree's depth limit `Q_MAX_DEPTH`, and the fields the report reads (node counts, depths,
cells) stay inside the crate.
