//! The report: the demo CFG through every analysis, the randomized battery on one seeded generator, then the ladders.
//! Run: cargo run --release -p cb-dataflow-analysis-framework

use dataflow_analysis_framework::checks::{self, Rng};

fn main() {
    print!("{}", checks::demo());
    print!("{}", checks::battery(&mut Rng::new(checks::SEED)));
    print!("{}", checks::ladders());
    println!("\nall assertions passed");
}
