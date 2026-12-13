//! The binary: runs the four parts in the order of the old single file. Each part prints its report as it goes, and a
//! failed check panics, so the binary exits with an error.

use vector_index_updates_persistence::checks::*;

fn main() {
    part_a_delete_strategies();
    part_b_large_scenario();
    part_c_model_test();
    for pass in 0..5 {
        part_d_concurrency(pass);
    }
    println!(
        "\nconcurrency: 4 readers x 300 searches x 5 passes against a writer that inserts, deletes and compacts: all invariants held"
    );
    println!("all index-operations checks passed");
}
