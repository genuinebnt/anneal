//! The checks: the three experiments of the old file, and the table rows they share. The binary and the tests both run
//! them, in order, on one generator. A failed check panics with the old message.

use crate::checks::pruning::{Shape, pruning_study};
use crate::checks::replication::replication_study;
use crate::data::{Mat, anisotropic, clusters, uniform};
use crate::spann::Spann;
use crate::{Rng, recall};

mod comparison; // the main comparison: SPANN-lite against the graph on one data set
mod pruning; // query-aware pruning against fixed nprobe at equal I/O
mod replication; // boundary replication at a fixed nprobe

pub use comparison::main_comparison;

/// The vector dimension of every data set.
const DIM: usize = 32;

struct Row {
    label: String,
    recall: f64,
    blocks: f64,
    requests: f64,
    lat: f64,
}

fn run_spann(
    sp: &Spann,
    queries: &Mat,
    truth: &[Vec<u32>],
    nprobe: usize,
    eps_q: f32,
    label: &str,
) -> Row {
    sp.dev.reset();
    let mut r = 0.0;
    for (i, t) in truth.iter().enumerate() {
        r += recall(&sp.search(queries.row(i), 10, nprobe, eps_q).0, t);
    }
    let nq = truth.len() as f64;
    Row {
        label: label.into(),
        recall: r / nq,
        blocks: sp.dev.blocks_read.get() as f64 / nq,
        requests: sp.dev.requests.get() as f64 / nq,
        lat: sp.dev.latency_us() / nq,
    }
}

fn print_rows(title: &str, rows: &[Row]) {
    println!("{title}");
    println!(
        "  {:<26} {:>9} {:>10} {:>9} {:>12}",
        "config", "recall@10", "blocks/q", "reads/q", "model us/q"
    );
    for r in rows {
        println!(
            "  {:<26} {:>9.3} {:>10.1} {:>9.1} {:>12.0}",
            r.label, r.recall, r.blocks, r.requests, r.lat
        );
    }
}

/// Experiment 1: replication at a FIXED nprobe, on four data shapes.
pub fn replication_studies(rng: &mut Rng) {
    let dim = DIM;
    println!("=== replication at FIXED nprobe (same centroids; recall@10 plain -> replicated) ===");
    for (name, all, must) in [
        (
            "separated",
            clusters(6000 + 100, dim, 40, 3.0, 0.5, rng),
            false,
        ),
        (
            "near-isotropic",
            clusters(6000 + 100, dim, 40, 0.5, 1.0, rng),
            false,
        ),
        // a continuous 8-dim manifold: every cell touches neighbours, so a large share of the points are boundary points
        ("boundary-heavy", anisotropic(6000 + 100, dim, 8, rng), true),
        ("uniform", uniform(6000 + 100, dim, rng), false),
    ] {
        let queries = Mat {
            n: 100,
            dim,
            v: all.v[6000 * dim..].to_vec(),
        };
        let data = Mat {
            n: 6000,
            dim,
            v: all.v[..6000 * dim].to_vec(),
        };
        replication_study(name, &data, &queries, 60, must, rng);
    }
}

/// Experiment 2: query-aware pruning against fixed nprobe at EQUAL mean blocks read, on five data shapes.
pub fn pruning_studies(rng: &mut Rng) {
    let dim = DIM;
    println!(
        "\n=== query-aware pruning vs fixed nprobe at EQUAL mean blocks (recall@10; in brackets: pruned minus fixed) ==="
    );
    for (name, all, shape) in [
        (
            "clustered",
            clusters(6000 + 300, dim, 40, 1.2, 1.0, rng),
            Shape::Structured,
        ),
        (
            "separated",
            clusters(6000 + 300, dim, 40, 3.0, 0.5, rng),
            Shape::Structured,
        ),
        (
            "manifold (8-dim)",
            anisotropic(6000 + 300, dim, 8, rng),
            Shape::Structured,
        ),
        (
            "near-isotropic",
            clusters(6000 + 300, dim, 40, 0.5, 1.0, rng),
            Shape::Isotropic,
        ),
        ("uniform", uniform(6000 + 300, dim, rng), Shape::Isotropic),
    ] {
        let queries = Mat {
            n: 300,
            dim,
            v: all.v[6000 * dim..].to_vec(),
        };
        let data = Mat {
            n: 6000,
            dim,
            v: all.v[..6000 * dim].to_vec(),
        };
        pruning_study(name, &data, &queries, 60, shape, rng);
    }
}
