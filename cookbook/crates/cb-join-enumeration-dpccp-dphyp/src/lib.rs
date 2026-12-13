//! RECIPE 751 (database): join enumeration: DPsize, DPsub, DPccp, DPhyp, top-down partitioning, and GOO/IDP/linearised heuristics for huge queries
//! LEVEL: advanced
//! Use in: query optimizers choosing a join order, plan-space explorers, benchmarks of join-ordering algorithms.   Run: cargo run --release -p cb-join-enumeration-dpccp-dphyp
//! COMMON USES: PostgreSQL (System-R style bottom-up DP, switches to the genetic GEQO search for big joins), DuckDB (DPhyp-style
//! enumeration over a hypergraph with a greedy fallback for large queries), HyPer/Umbra (DPhyp plus the adaptive linearised
//! search of Neumann et al. for hundreds of relations), MySQL 8 (greedy search with depth bound), Orca/Calcite (join-order
//! rules inside a memo), and any ORM-free SQL generator that must keep a 30-table join tractable.
//! Course: CMU 15-799 Query Optimization (Spring 2025), lectures 07-08 (join ordering: bottom-up and top-down)
//!
//! WHAT: a join QUERY GRAPH has one node per relation and one edge per join predicate (with a selectivity). A plan is a bushy
//! binary tree; with the classic C_out cost (the sum of the cardinalities of all intermediate results) the best tree can be
//! found by dynamic programming over CONNECTED SUBSETS of relations, never forming a cross product. The algorithms differ only
//! in HOW they walk the subsets, which decides how many useless candidates they test before reaching the same optimum.
//!
//! * DPsize  : by plan size s, combine every plan of size s1 with every plan of size s-s1; test disjointness + connectedness.
//!             Wastes work on overlapping or unconnected pairs (chains and stars especially).
//! * DPsub   : for every subset S (numeric order) try every split S = S1 + S2. Wastes work on unconnected splits.
//! * DPccp   : Moerkotte/Neumann. Enumerate each connected-subgraph / connected-complement PAIR exactly once with
//!             EnumerateCsg / EnumerateCmp. The number of calls equals the number of pairs, which has closed forms:
//!             chain (n^3-n)/6, star (n-1)*2^(n-2), clique (3^n - 2^(n+1) + 1)/2. Nothing is wasted, but it needs a simple graph.
//! * DPhyp   : the same neighbourhood idea over a HYPERgraph. A hyperedge (u, v) joins two SETS of relations and models complex
//!             predicates (`R0.a + R1.b = R2.c`) or reordering constraints (an outer join may not move past a relation, so its
//!             hyperedge's endpoints contain all of that relation's inputs). Representatives (the minimal element of each
//!             non-subsumed hypernode) keep the enumeration duplicate-free.
//! * TOP-DOWN: memoised recursion on the set S asking a PARTITIONING function for all (S1, S2) splits. `naive` generates all
//!             2^(|S|-1) subsets and tests both halves for connectedness (the generate-and-test of DeHaan/Tompa); `branch` grows a
//!             connected side C branch by branch with an exclusion set, so every connected C is produced exactly once and only the
//!             complement is tested (a simplified cousin of Fender/Moerkotte's MinCutBranch, which also avoids testing the
//!             complement). A top-down search can add branch-and-bound pruning, which bottom-up DP cannot.
//! * HEURISTICS for 50-200 relations (exact DP is exponential): GOO (greedy: always join the two linked clusters with the smallest
//!   result), IDP (iterative DP: run exact DP over at most k clusters, collapse the best sub-plan into one cluster, repeat) and the
//!   ADAPTIVE LINEARISED search (order the relations by a greedy linear order, then solve the interval DP optimally in O(n^3) so
//!   each subtree is a contiguous run of that order; Neumann et al. choose per query between exact, linearised and IDP by
//!   estimated search-space size, mirrored by `adaptive`).
//!
//! WHY: the optimizer's own runtime is part of query latency. DPccp/DPhyp touch only useful pairs; chains and cycles are cheap
//! even at 20+ relations, cliques explode at ~15, and beyond that a heuristic trades plan quality for time (see the table).
//!
//! CHECKS (asserts): on 2000 random queries (n <= 10, chain/cycle/star/clique/random) DPsize, DPsub, DPccp, DPhyp and both
//! top-down variants return the SAME optimal cost and the same number of csg-cmp pairs; for n <= 6 also equal to memo-less brute
//! force; DPccp's pair counts match the closed forms; DPhyp equals DPsub and brute force on random HYPERgraphs; every heuristic
//! never beats the optimum, IDP with k = n equals it, and the linearised DP never loses to its own left-deep order.
//! Timings are printed, never asserted.
//! Read: Adaptive Optimization of Very Large Join Queries (T. Neumann et al., SIGMOD 2018)   Optimal Top-Down Join Enumeration
//!       (D. DeHaan et al., SIGMOD 2007)   Counter Strike: Generic Top-Down Join Enumeration for Hypergraphs (P. Fender et al.,
//!       VLDB 2013)   A New, Highly Efficient, and Easy To Implement Top-Down Join Enumeration Algorithm (P. Fender et al., VLDB
//!       2011)   Dynamic Programming Strikes Back (G. Moerkotte, T. Neumann, SIGMOD 2008)   schedule:
//!       https://15799.courses.cs.cmu.edu/spring2025/schedule.html
#![allow(clippy::doc_lazy_continuation, clippy::doc_overindented_list_items)] // the header above is the page's text, kept as it was

// Read the modules in this order: util (bitmask sets), graph (the hypergraph and the DP table), query (the
// large-query form and its shapes), bottom_up (DPsize, DPsub, DPccp, DPhyp), top_down (partitioning and brute force),
// heuristics (GOO, IDP, linearised DP, adaptive). The checks and the tables live under checks/.
mod bottom_up; // the four bottom-up dynamic programs
mod graph; // bitmask hypergraph, subset cardinalities, the DP table, EXPLAIN, random hypergraphs
mod heuristics; // GOO, IDP, the linearised interval DP and the adaptive choice
mod query; // pairwise-predicate queries for up to a few hundred relations; the five shapes
mod top_down; // memoised top-down search with two partitioning functions; brute force
mod util; // the generator, float equality and bitmask helpers

pub mod checks;
pub use util::Rng;
