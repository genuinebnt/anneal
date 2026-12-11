//! RECIPE 4110 (database): a property-graph traversal engine, as in Neo4j, Kuzu, and the graph layers of TigerGraph and Memgraph.
//! LEVEL: advanced
//! Use in: understanding how a graph database stores adjacency, why "friends of friends" is a scan of two short arrays and not a
//! join, what variable-length path patterns mean, and why triangle queries break binary join plans.
//! Run: cargo run --release -p cb-property-graph-traversal
//!
//! WHAT: the physical layer under a pattern language such as Cypher.
//! * `graph.rs`: compressed sparse row (CSR) storage, forward and reverse, with edges sorted by (type, destination) so that one
//!   relationship type of one vertex is a contiguous slice found by binary search.
//! * `bfs.rs`: top-down BFS, Beamer's direction-optimising BFS (switch to a bottom-up scan when the frontier is huge), bidirectional
//!   shortest path, and Dijkstra.
//! * `paths.rs`: variable-length expansion `(a)-[*min..max]->(b)` under three meanings (walk, trail, simple path), and chain patterns
//!   counted flat versus factorised.
//! * `triangles.rs`: the triangle query by a binary join plan (materialises every two-edge path) and by sorted-list intersection
//!   (a worst-case-optimal join), with the effect of ordering vertices by degree.
//! * `generate.rs`: seeded graph generators (preferential attachment, a hub instance, random).
//!
//! Every algorithm is tested against a plainly written reference on many random graphs, including empty graphs, self-loops, parallel
//! edges and unreachable targets. Speed figures in the README come from `main.rs`; tests assert only counts.
//!
//! COMMON USES: Neo4j (Expand operators, shortest path), Kuzu (CSR, factorisation, WCOJ), TigerGraph, Memgraph, GraphBLAS-style BFS in
//! Ligra and GAP, SQL/PGQ in Oracle and DuckPGQ, Postgres recursive CTEs for the same queries.
//! Read: https://www.cidrdb.org/cidr2023/papers/p48-jin.pdf (Kuzu, CIDR 2023),
//! https://dl.acm.org/doi/10.5555/2388996.2389013 (Beamer, Asanovic, Patterson: Direction-Optimizing BFS, SC 2012) and
//! https://arxiv.org/abs/1203.1952 (Ngo, Porat, Re, Rudra: worst-case optimal join algorithms)
#![allow(clippy::doc_lazy_continuation)] // the header above is the page's text, kept as it was
#![allow(clippy::needless_range_loop)] // loops over vertex ids index several parallel arrays at once

pub mod bfs;
pub mod generate;
pub mod graph;
pub mod paths;
pub mod triangles;
