//! The binary: runs every check, in the order of the old single file. Each check prints its tree's report as it goes,
//! and a failed check panics, so the binary exits with an error.

use bw_tree_latch_free::checks::*;
use bw_tree_latch_free::{CONSOL, MAX_PAGE};

fn main() {
    println!(
        "Bw-tree: MAX_PAGE={MAX_PAGE}, CONSOL={CONSOL}, {THREADS} threads x {OPS_PER_THREAD} ops per phase"
    );
    sequential_differential();
    starved_consolidators_stay_bounded();
    stalled_splitter_is_helped();
    disjoint_concurrent();
    overlapping_linearizable();
    println!("all assertions passed");
}
