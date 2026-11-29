//! The demo: every check in the old order on one seeded generator, then the bits-per-sample table.
//! Run: cargo run --release -p cb-timeseries-gorilla

use timeseries_gorilla::checks::{
    Rng, SEED, table, test_bit_io, test_policies, test_round_trips, test_simple8b_and_tags,
};

fn main() {
    let mut rng = Rng::new(SEED);
    test_bit_io();
    test_policies();
    test_simple8b_and_tags(&mut rng);
    test_round_trips(&mut rng);
    table(&mut rng);
    println!("\nall timeseries_gorilla checks passed");
}
