//! RECIPE 277 (geometry): spatial search structures: k-d tree, quadtree, STR R-tree, grid hash, BK-tree, VP-tree.
//! LEVEL: advanced
//! Use in: GIS and map queries, game collision/neighbour search, nearest-neighbour ML features, fuzzy matching and spell checking.   Run: cargo run --release -p cb-spatial-search-structures
//! OVERFLOW-CHECKS: the grid hash's overflow check only fails with them; `check.sh` runs this file a second time with them.
//!
//! WHAT: six indexes that answer "what is near this?" without scanning everything. Every one is verified against a
//! brute-force oracle on seeded random data. For all but the grid the work done is COUNTED (nodes visited / distance
//! evaluations), so the speed-up is a number, not a claim.
//!  1. K-D TREE: median split on a cycling axis (select_nth, implicit balanced layout in one index array). Nearest neighbour
//!     with branch pruning (skip the far side when the splitting plane is farther than the best so far), k-nearest with a
//!     bounded max-heap, orthogonal range (box) query. The CURSE OF DIMENSIONALITY table (d = 2, 5, 10, 20) shows pruning
//!     collapsing: in 2-D a query touches a tiny fraction of n, in 20-D nearly every node, because in high dimensions all
//!     points are almost equally far away and a sphere around the query crosses almost every splitting plane.
//!  2. REGION QUADTREE for 2-D points: a leaf splits into four equal quadrants at a capacity; range and nearest queries.
//!  3. R-TREE bulk-loaded with SORT-TILE-RECURSIVE (STR): sort by x into vertical slices, sort each slice by y, pack M per
//!     node, repeat on the node boxes. Stores rectangles (not points); window query equals a linear scan.
//!  4. UNIFORM GRID / SPATIAL HASH with cell size = the query radius: a fixed-radius neighbour query inspects 3x3 cells.
//!  5. BK-TREE for a discrete metric (Levenshtein): children keyed by distance to the parent; the triangle inequality
//!     lets a radius-r query visit only children whose key is within r of the query's distance. "Words within 2 edits".
//!  6. VP-TREE (vantage point): split by distance to a pivot (inside / outside radius mu); needs only a metric, so the same
//!     code indexes Euclidean vectors and strings.
//!
//! WHICH INDEX FOR WHICH WORKLOAD (printed at the end too): low-dimensional static points -> k-d tree; points inserted
//! over time in 2-D/3-D maps -> quadtree/octree; rectangles/polygons on disk -> R-tree (STR for static, R*-tree for
//! dynamic); many moving objects with a known interaction radius (games, particles) -> grid; strings/edit distance ->
//! BK-tree; arbitrary metric, moderate intrinsic dimension -> VP-tree; high-dimensional embeddings (50-1000 dims) ->
//! approximate indexes, see ivf_flat (IVF-Flat), hnsw_lite (HNSW), vamana_diskann_lite (Vamana/DiskANN), product_quantization (product quantization).
//!
//! LIMITS: teaching versions, built for finite coordinates (NaN is not handled). The quadtree covers only the unit square and
//! refuses points outside it. The R-tree is bulk-loaded and takes no later inserts; its fan-out must be at least 2. The grid
//! answers only radii from 0 up to its cell size, and a distance within rounding error of a cell edge is not specially treated.
//! The BK-tree and the string demo measure edit distance in BYTES, so one changed non-ASCII letter can count as two edits.
//!
//! COMMON USES: GIS bounding-box queries and spatial joins in geospatial databases (R-tree family, as in PostGIS GiST
//! indexes and SQLite's R*Tree module); collision culling and neighbour lookup in games and particle simulations (grids and
//! quadtrees); nearest-neighbour lookups in point-cloud processing and k-NN classifiers (k-d trees, as in scikit-learn
//! and SciPy); spell-check suggestions and near-duplicate detection (BK-trees); metric-space search over fingerprints.
//! Read: The Art of Computer Programming Vol 3 (Sorting and Searching), 6.5 "Retrieval on Secondary Keys"
//! Read: The Algorithm Design Manual (Skiena), catalog entries "Kd-Trees" and "Nearest Neighbor Search"
//! Read: https://en.wikipedia.org/wiki/K-d_tree
//! Read: https://en.wikipedia.org/wiki/R-tree
//! Read: https://en.wikipedia.org/wiki/BK-tree
//! Read: https://en.wikipedia.org/wiki/Vantage-point_tree

// Read the indexes in the header's order: kdtree, quadtree, rtree, grid, bktree, vptree. Each is self-contained; they
// share only the two distances in metrics and, for the VP-tree's pivots, the generator in rng. The brute-force oracles
// and the report are in checks/.
mod bktree; // 5. BK-tree over edit distance
pub mod checks;
mod grid; // 4. uniform grid / spatial hash
mod kdtree; // 1. k-d tree: nearest, k-nearest, box query
mod metrics; // dist2 and levenshtein
mod quadtree; // 2. region quadtree on the unit square
mod rng; // the seeded generator
mod rtree; // 3. STR bulk-loaded R-tree of rectangles
mod vptree; // 6. vantage-point tree over any metric

pub use bktree::BkTree;
pub use grid::Grid;
pub use kdtree::KdTree;
pub use metrics::{dist2, levenshtein};
pub use quadtree::{Q_CAP, Quadtree};
pub use rng::Rng;
pub use rtree::{RTree, Rect};
pub use vptree::VpTree;
