//! RECIPE 891 (algorithms): linear programming: the simplex method, duality, sensitivity, LP models, branch and bound.
//! LEVEL: advanced
//! Use in: resource allocation, scheduling relaxations, flow/matching, any "maximise a linear objective under linear limits" problem.   Run: cargo run --release -p cb-linear-programming-simplex
//! COMMON USES: production planning and diet/blending models, network flow and transport, LP relaxations inside MIP solvers (branch and bound), pricing/revenue management, cluster schedulers that round LP solutions.
//! Course: CMU 15-850 / 15-859 style LP lectures; Chvatal "Linear Programming" chapters 2-5 (tableaus, degeneracy, duality).
//!
//! WHAT: a dense-tableau simplex solver for  max c.x  s.t.  A x <= b,  x >= 0  (rows with b < 0 are allowed).
//!   * Phase 1 / phase 2: rows with negative b are multiplied by -1 and receive an artificial variable;
//!     phase 1 maximises -(sum of artificials); a negative optimum proves INFEASIBILITY. Phase 2 optimises c.
//!   * Two pivot rules: Dantzig (most negative reduced cost, fast in practice, can CYCLE on degenerate vertices)
//!     and Bland (smallest index for entering and leaving variable, provably terminates). Beale's classic example
//!     below cycles under Dantzig and is detected by remembering every basis visited.
//!   * UNBOUNDED is detected when the entering column has no positive entry (the ratio test has no leaving row).
//!   * DUAL values are read off the final tableau (reduced cost of each slack column). We check dual feasibility
//!     (y >= 0, A^T y >= c), strong duality (b.y == c.x), complementary slackness, and cross-check by solving the
//!     dual LP as an independent LP.
//!   * SENSITIVITY: the interval of each b_i over which the final basis stays feasible (so the optimum moves exactly
//!     y_i per unit), and how far a non-basic cost can rise before the variable enters the basis (its reduced cost).
//!   * MODELS: diet problem (>= constraints => phase 1), max-flow as an LP (checked against Edmonds-Karp), bipartite
//!     matching (the LP is integral: totally unimodular matrix), and a tiny branch and bound for integer programs
//!     (0/1 knapsack against a DP oracle, assignment against brute-force permutations).
//! WHY: the simplex method walks along vertices of the feasible polytope, improving the objective each pivot.
//! Degenerate vertices (several bases for one vertex) are where the walk can stall or loop; Bland's rule trades speed
//! for a termination proof. Duality gives a certificate of optimality and economic meaning (shadow prices).
//! Verification: 1500 random small LPs (made bounded by a box row) are compared with brute-force enumeration of all
//! vertices (every choice of n tight constraints among the m rows and n non-negativity bounds).
//! Read: Chvatal, "Linear Programming" (W.H. Freeman, 1983); Beale 1955 "Cycling in the dual simplex algorithm" (title only, not read);
//! https://en.wikipedia.org/wiki/Bland%27s_rule and https://en.wikipedia.org/wiki/Simplex_algorithm and https://en.wikipedia.org/wiki/Linear_programming
//! TRY NEXT:
//!   - [S] In `solve`, change the phase-2 `allowed` bound from `n + m` to `ncols` (let artificial columns re-enter). Predict which random-LP check fails first, then run it.
//!   - [S] Predict, then measure with `iters`, whether Dantzig or Bland needs fewer pivots on the 1500 random LPs; print the two totals and explain the gap.
//!   - [M] Add cost ranging for BASIC variables (needs the row of the basic variable in the final tableau) and test it by re-solving with c_j moved to each end of the range.
//!   - [M] Replace the `Vec<Vec<f64>>` tableau with a revised simplex that keeps only B^-1 and recomputes reduced costs; assert it matches `solve` on the random LPs.
//!   - [A] PROJECT: combine with `max_flow_dinic` (or `parallel_sample_sort_radix` for the sorted-index trick) by building a min-cost-flow LP, solving it here, and comparing with a successive-shortest-paths implementation on random graphs; also port `branch_and_bound` to best-first order using a BinaryHeap keyed on the relaxation bound.

#![allow(clippy::doc_lazy_continuation)] // the header above is the page's text, kept as it was

// Read the modules in the order the solver is built: the LP type, the simplex solver, then branch and bound on top of
// it. The checks, with the brute-force oracle and the LP models they solve, live in `checks/`.
mod branch_and_bound; // model 4's solver: depth-first branch and bound over LP relaxations
mod lp; // the LP type (max c.x, A x <= b, x >= 0), its dual, and the tolerance
mod simplex; // the two-phase tableau simplex, pivot rules, duals and sensitivity

pub mod checks;

pub use branch_and_bound::{BnB, branch_and_bound};
pub use lp::Lp;
pub use simplex::{Outcome, Rule, Solution, rhs_range, solve};
