//! The demo: run every check in the order of the old single file. The checks print the report as they go: the
//! building blocks, the model test, the larger collection's tables, the concurrency run and a scripted session.
//! A failed check panics, so the binary exits with an error.

use mini_vector_database::Rng;

use mini_vector_database::checks::*;

fn main() {
    let mut rng = Rng::new(877);
    test_bitmap(&mut rng);
    test_filter_language(&mut rng);
    println!(
        "bitmaps match BTreeSet; 3000 filters round-trip through printer and parser; malformed and over-deep input rejected"
    );
    test_wal_cuts(&mut rng);
    model_tests();
    large_collection(&mut rng);
    test_hostile_snapshots(&mut rng);
    for pass in 0..5 {
        stress_pass(pass);
    }
    println!(
        "\nconcurrency: 5 passes of 4 readers x 150 rounds against 1 writer with compaction: no torn, stale, deleted or filtered rows seen"
    );
    scripted_session();
    println!("\nall mini vector database checks passed");
}
