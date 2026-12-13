//! The demo: gapfill, chunk exclusion and compression, one continuous aggregate, then 2000 random workloads against the
//! oracle. These are the same checks `cargo test` runs.   Run: cargo run --release -p cb-hypertables-continuous-aggregates

use hypertables_continuous_aggregates::checks::{
    Rng, SEED, demo_cagg, demo_pruning_and_compression, random_workloads, test_gapfill,
};

fn main() {
    let mut rng = Rng::new(SEED);
    test_gapfill(&mut rng);
    demo_pruning_and_compression(&mut rng);
    demo_cagg();

    random_workloads(2000);
    println!("\nall hypertables_continuous_aggregates checks passed");
}
