//! Experiment 2: query-aware pruning against fixed nprobe at EQUAL mean blocks read. Pruning should win on structured
//! data and lose on near-isotropic data.

use crate::Rng;
use crate::checks::{Row, run_spann};
use crate::data::{Mat, exact_topk};
use crate::spann::{Layout, REPL_EPS, Spann, balanced_kmeans};

/// Recall of fixed probing when it is given the same mean number of blocks: linear interpolation on the fixed-nprobe curve.
/// `fixed[i]` is the row for nprobe = i + 1. The chord is achievable by mixing the two neighbouring nprobe values at random.
fn fixed_recall_at(fixed: &[Row], blocks: f64) -> f64 {
    let i = fixed
        .iter()
        .position(|r| r.blocks >= blocks)
        .expect("fixed curve must reach this block budget");
    if i == 0 {
        return fixed[0].recall; // flatters fixed probing slightly: below nprobe=1 it gets the full nprobe=1 recall
    }
    let (a, b) = (&fixed[i - 1], &fixed[i]);
    a.recall + (b.recall - a.recall) * (blocks - a.blocks) / (b.blocks - a.blocks)
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Shape {
    /// Clusters or a low-dimensional manifold: pruning is expected to win.
    Structured,
    /// Close to one isotropic blob: pruning is expected to lose.
    Isotropic,
}

/// Dynamic pruning against fixed nprobe at EQUAL mean blocks read.
pub(crate) fn pruning_study(
    name: &str,
    data: &Mat,
    queries: &Mat,
    k_cent: usize,
    shape: Shape,
    rng: &mut Rng,
) {
    let truth: Vec<Vec<u32>> = (0..queries.n)
        .map(|i| exact_topk(queries.row(i), data, 10))
        .collect();
    let cap = (1.25 * data.n as f64 / k_cent as f64).ceil() as usize;
    let (cents, _) = balanced_kmeans(data, k_cent, cap, 6, rng);
    let (sp, _) = Spann::build(data, &cents, k_cent, REPL_EPS, 8, Layout::Aligned);
    let fixed: Vec<Row> = (1..=k_cent)
        .map(|p| run_spann(&sp, queries, &truth, p, 1e9, ""))
        .collect();
    let mut line = format!("{name:<18}");
    for eps in [0.05f32, 0.10, 0.20] {
        let pruned = run_spann(&sp, queries, &truth, k_cent, eps, "");
        let delta = pruned.recall - fixed_recall_at(&fixed, pruned.blocks);
        line += &format!(
            " | eps_q={eps:.2}: {:.3} at {:>5.1} blocks ({delta:+.3})",
            pruned.recall, pruned.blocks
        );
        // The data and seed are fixed, so these are deterministic. eps_q=0.20 is printed only: on the manifold set the sign flips there.
        match shape {
            Shape::Structured if eps < 0.15 => assert!(
                delta > 0.005,
                "{name}: pruning should beat fixed nprobe at equal I/O (eps_q {eps}, delta {delta:+.4})"
            ),
            Shape::Isotropic if eps == 0.10 => assert!(
                delta < 0.0,
                "{name}: expected the documented failure case, pruning below fixed nprobe (delta {delta:+.4})"
            ),
            _ => {}
        }
    }
    println!("{line}");
}
