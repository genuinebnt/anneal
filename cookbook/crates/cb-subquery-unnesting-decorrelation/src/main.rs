//! The demo: the COUNT bug, NOT IN with a NULL, EXISTS and LATERAL (with their plans), then the differential test and
//! the cost table. These are the same checks `cargo test` runs.   Run: cargo run --release -p cb-subquery-unnesting-decorrelation

use subquery_unnesting_decorrelation::checks::{
    Rng, SEED, demo_count_bug, demo_exists_and_lateral, demo_not_in, differential, scale_demo,
};

fn main() {
    let mut rng = Rng::new(SEED);
    demo_count_bug();
    demo_not_in();
    demo_exists_and_lateral();
    differential(&mut rng);
    scale_demo(&mut rng);
    println!("all subquery unnesting checks passed");
}
