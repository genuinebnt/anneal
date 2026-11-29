# cb-linear-programming-simplex

A linear-programming solver you can read in an afternoon: the two-phase simplex method on a dense tableau, with two
pivot rules, dual values and sensitivity ranges. On top of it sit four classic models (diet, max-flow, bipartite
matching) and a small branch and bound for integer programs.

This was once a single 1,000-line example file. It is now a crate, with one module for each part, so you can read one
part at a time. The behaviour and the checks are the same as before. `src/lib.rs` keeps the original header: what the
solver does, why degenerate vertices matter, and what to try next.

## Run it

From the `cookbook/` folder:

```sh
cargo run --release -p cb-linear-programming-simplex   # run every check and print what it found
cargo test --release -p cb-linear-programming-simplex  # the same checks, one test each, plus unit tests
```

Every random LP comes from a seeded generator, so two runs print exactly the same numbers.

## Reading order

Read the modules in the order the solver is built: the problem, the solver, then the search that uses the solver.

| File | What it holds |
|---|---|
| `src/lp.rs` | The LP type (maximise c.x subject to A x <= b, x >= 0), its dual in the same form, and the tolerance. |
| `src/simplex.rs` | The solver: pivots, the Dantzig and Bland rules, phase 1 and phase 2, duals, and the range of each b_i. |
| `src/branch_and_bound.rs` | Integer programs: solve the LP relaxation, branch on the most fractional variable, cut off what cannot win. |

The checks have their own folder. The LP models live there too, because each one exists to be checked against
an independent answer.

| File | What it holds |
|---|---|
| `src/checks/mod.rs` | The seeded generator, and `run` and `run_models_through`, which run the checks in order. |
| `src/checks/oracle.rs` | The brute-force oracle (enumerate every vertex) and the random small LPs it judges. |
| `src/checks/basics.rs` | The textbook LP, unbounded and infeasible LPs, Beale's cycling example, and 1500 random LPs. |
| `src/checks/models.rs` | The diet problem, max-flow as an LP against Edmonds-Karp, and bipartite matching against Kuhn. |
| `src/checks/integer.rs` | Branch and bound on 0/1 knapsack against a DP, and on assignment against every permutation. |
| `src/main.rs` | The binary: runs every check. |
| `tests/checks.rs` | One test for each check, and one that pins the counts the binary prints. |
| `tests/api.rs` | The public API, used the way a reader would use it. |

Unit tests sit at the bottom of the module they test.

The modules form a chain: `simplex` uses `lp`, and `branch_and_bound` uses both.

## Why the checks live in the library

The page tells readers to `cargo run` the recipe and read what it prints. So the binary has to run the checks, and
the tests have to run the same ones. Both can only reach the library, so the checks live in `src/checks/`.

The first four checks seed their own inputs. The four model checks share one generator, as they did in the single
file, so their inputs depend on the checks before them. That is why `run_models_through(3)` runs max-flow and
matching before knapsack.

## What is public

- `Lp`: build an LP with `Lp::new(a, b, c)`, and get its dual with `dual`.
- `solve`, `Rule` and `Outcome`: solve under a pivot rule and see how it ended.
- `Solution`: the optimal point, objective, duals and pivot count (`x`, `obj`, `y`, `iters`), and `rhs_range`.
- `branch_and_bound` and `BnB`: the integer search and its result.
- `checks`, with `run`, `run_models_through` and `ModelCounts`, which the binary and the tests need.

The fields of `Lp`, `Solution` and `BnB` are visible inside the crate only. The checks build LPs by naming the three
fields (`Lp { a, b, c }`), as the single file did, and read the tableau data a solution carries; nothing outside needs
more than the methods above.
