//! The binary: runs both parts in the order of the old single file. Each part prints its tables as it goes, and a
//! failed check panics, so the binary exits with an error.

use filtered_ann_hybrid_search::checks::{part_filtered, part_hybrid};

fn main() {
    part_filtered();
    part_hybrid();
    println!("\nall filtered-ANN and hybrid-search checks passed");
}
