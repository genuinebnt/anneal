//! The demo: runs every check (the same ones `cargo test` runs) in order on one seeded generator, and prints what each
//! found.   Run: cargo run --release -p cb-asof-joins-gap-filling

use asof_joins_gap_filling::checks::{
    Rng, SEED, test_asof, test_policies, test_resample, test_time_zones, test_tolerance_table,
    test_window_and_interval,
};

fn main() {
    let mut rng = Rng::new(SEED);
    test_asof(&mut rng);
    test_window_and_interval(&mut rng);
    test_resample(&mut rng);
    test_policies(&mut rng);
    test_tolerance_table(&mut rng);
    test_time_zones();
    println!("\nall asof_joins_gap_filling checks passed");
}
