//! The checks, one module per group of sections of the old report. `cargo test` runs each one as a test
//! (`tests/checks.rs`), and [`run`] runs them all in the report's order for the binary. Each index is checked against a
//! brute-force oracle; each check returns the lines it reports and panics with a message that says what broke.

mod edges; // empty indexes, k = 0, arguments at the limits
mod kdtree; // 1. the k-d tree and the curse of dimensionality
mod metric; // 5. the BK-tree and 6. the VP-tree
mod planar; // 2. quadtree, 3. STR R-tree, 4. grid hash

pub use edges::edge_cases;
pub use kdtree::kd_tree;
pub use metric::{bk_tree, random_words, vp_tree};
pub use planar::{grid, quadtree, rtree};

use crate::Rng;

/// The seed of the one generator the binary threads through every section, in order.
pub const SEED: u64 = 277;

/// Runs every check in the report's order, one generator through all of them, and hands each line to `out` as soon
/// as its check has passed. The table of which index suits which workload comes last, before the edge cases.
pub fn run(out: &mut dyn FnMut(&str)) {
    let mut rng = Rng::new(SEED);
    let mut show = |lines: Vec<String>| lines.iter().for_each(|l| out(l));
    show(kd_tree(&mut rng));
    show(quadtree(&mut rng));
    show(rtree(&mut rng));
    show(grid(&mut rng));
    let words = random_words(&mut rng);
    show(bk_tree(&mut rng, &words));
    show(vp_tree(&mut rng, &words));
    show(workload_table());
    edge_cases();
}

/// Which index for which workload: the header's advice, as a table.
pub fn workload_table() -> Vec<String> {
    let mut out = Vec::new();
    out.push("\n  workload                                    -> index".to_string());
    for (w, i) in [
        ("low-dim static points (<= ~10 dims)", "k-d tree"),
        ("2-D/3-D points inserted over time", "quadtree / octree"),
        (
            "rectangles/polygons, disk-based GIS",
            "R-tree (STR bulk load if static)",
        ),
        (
            "moving objects with known radius (games)",
            "uniform grid / spatial hash",
        ),
        ("spell check, edit-distance search", "BK-tree"),
        ("any metric, modest intrinsic dimension", "VP-tree"),
        (
            "embeddings with 100+ dims",
            "approximate: IVF, HNSW, DiskANN, product quantization",
        ),
    ] {
        out.push(format!("  {w:<43} -> {i}"));
    }
    out
}
