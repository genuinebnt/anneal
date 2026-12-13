//! The demo: bit-packing edge cases, row vs column layout, every check (the same ones `cargo test` runs) and the size
//! and scan-speed tables.   Run: cargo run --release -p cb-columnar-encodings

use columnar_encodings::checks::{
    Rng, SEED, bit_packing_edge_cases, demo_dictionaries, demo_layout, demo_scan_speed, size_table,
    test_round_trips, test_scans,
};

fn main() {
    let mut rng = Rng::new(SEED);

    bit_packing_edge_cases();

    demo_layout();
    test_round_trips(&mut rng);
    test_scans(&mut rng);
    demo_dictionaries(&mut rng);
    size_table(&mut rng);
    demo_scan_speed(&mut rng);
    println!("ok");
}
