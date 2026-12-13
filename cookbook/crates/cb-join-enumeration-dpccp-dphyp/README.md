# cb-join-enumeration-dpccp-dphyp

How an optimizer picks a join order. With the C_out cost, the best bushy tree is found by dynamic programming over
connected subsets of relations. The classic algorithms all find the same optimum. They differ only in how many
useless candidates they test on the way, and that decides how large a query they can handle.

- **Bottom up:** DPsize, DPsub, DPccp (only connected-subgraph / complement pairs, nothing wasted) and DPhyp (the
  same walk over a hypergraph, for complex predicates and outer-join constraints).
- **Top down:** memoised recursion with two partitioning functions, generate-and-test and connected-side branching.
- **Heuristics** for 50 to 200 relations: GOO, IDP, the linearised interval DP, and an adaptive choice between them.

Everything is checked against everything else and against brute force, on thousands of random queries.

This was once a single 1,350-line example file. It is now a crate with one module for each stage, so you can read
one algorithm family at a time. The behaviour and the checks are the same as before. `src/lib.rs` keeps the
original header: each algorithm, why the optimizer's own runtime matters, and the papers to read.

## Run it

From the `cookbook/` folder:

```sh
cargo run --release -p cb-join-enumeration-dpccp-dphyp   # two plans, every check, then the tables
cargo test --release -p cb-join-enumeration-dpccp-dphyp  # the same checks, one test each, plus unit tests
```

The large-query table prints milliseconds, which depend on your machine. Timings are printed, never asserted.

## Reading order

Each file uses only the files above it.

| File | Stage |
|---|---|
| `src/util.rs` | The seeded generator, float equality, and bitmask sets of relations. |
| `src/graph.rs` | The bitmask hypergraph, the cardinality of every subset, the DP table, EXPLAIN, random hypergraphs. |
| `src/query.rs` | The large-query form (pairwise predicates, hundreds of relations) and the five query shapes. |
| `src/bottom_up.rs` | DPsize, DPsub, DPccp and DPhyp. |
| `src/top_down.rs` | Top-down search with two partitioning functions, and memo-less brute force. |
| `src/heuristics.rs` | GOO, IDP, the linearised interval DP and the adaptive choice. |

The checks have their own files.

| File | What it holds |
|---|---|
| `src/checks/correctness.rs` | All exact algorithms agree; DPccp's closed forms; DPhyp on hypergraphs; heuristics never beat the optimum. |
| `src/checks/tables.rs` | The demo plans and the effort, quality and large-query tables. |
| `tests/checks.rs` | One test for each check. |
| `src/main.rs` | The demo binary. |

Unit tests sit at the bottom of the module they test.

## Why the checks live in the library

The page tells readers to `cargo run` the recipe and read the tables. So the binary has to run the checks, and the
tests have to run the same ones. Both can only reach the library, so `src/checks/` lives there. Each check prints
its part of the report (or returns the counts the binary prints) and panics with a clear message when something is
wrong. Under `cargo test` the printing is captured.

## What is public

- `checks`, with one function per check or table.
- `Rng`, the seeded generator. The binary threads one generator through five checks in a fixed order, exactly as
  the single file did, so it has to hold it. That is the only reason it is public.

Every stage is `pub(crate)`: visible to the other stages, not to the outside world.
