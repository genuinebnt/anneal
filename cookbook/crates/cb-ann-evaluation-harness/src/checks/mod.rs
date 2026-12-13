//! The checks and the experiments. The binary calls `run`, which runs them all in the order of the old single file
//! from ONE generator, so its output is the same on every run. `tests/checks.rs` runs `run` once and pins a few of
//! its numbers, and also runs each check on its own.

mod datasets; // three datasets swept over three indexes, and the summary table
mod difficulty; // the curse of dimensionality, LID on manifolds, out-of-distribution queries
mod instruments; // the metrics on hand cases, metamorphic trials, ties, Pareto

use crate::Rng;

pub use datasets::{DatasetResult, compare_datasets};
pub use difficulty::{curse_of_dimensionality, lid_sees_the_manifold, out_of_distribution};
pub use instruments::{test_metamorphic, test_metrics_by_hand, test_pareto, test_ties};

/// The seed of the binary's one generator.
pub const SEED: u64 = 0x875_875;

/// A few of the numbers the binary prints, so a test can pin the exact run.
#[derive(Debug, Clone)]
pub struct Summary {
    pub ties_id_recall: f64,
    pub datasets: Vec<DatasetResult>,
    pub manifold_lids: Vec<f64>,
    pub out_of_distribution: Vec<Vec<f64>>,
}

/// Everything the binary does, in order, from one generator seeded with `SEED`. Prints the report as it goes and
/// panics when a check fails.
pub fn run() -> Summary {
    let mut rng = Rng::new(SEED);
    test_metrics_by_hand();
    test_metamorphic(&mut rng);
    test_pareto(&mut rng);
    println!(
        "metric checks passed: hand cases, 2000 metamorphic trials, 3000 Pareto trials against an O(n^2) oracle"
    );
    let ties_id_recall = test_ties(&mut rng);
    println!(
        "\nColumns marked * are wall-clock numbers from this machine and run; nothing is asserted about them."
    );
    let datasets = compare_datasets(&mut rng);
    curse_of_dimensionality(&mut rng);
    let manifold_lids = lid_sees_the_manifold(&mut rng);
    let out_of_distribution = out_of_distribution(&mut rng);
    println!("\nall ANN evaluation harness checks passed");
    Summary {
        ties_id_recall,
        datasets,
        manifold_lids,
        out_of_distribution,
    }
}
