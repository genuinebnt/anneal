//! The binary: runs every check, in the order of the old single file. Each check prints its lines or table as it goes,
//! and a failed check panics, so the binary exits with an error.

use lsm_compaction_strategies::checks::*;

fn main() {
    check_bloom_and_monkey();
    let mut reports = run_matrix();
    check_tradeoffs(&reports);
    check_filters(&mut reports);
    check_tombstones(&mut reports);
    check_fifo_ttl();

    println!("\nall LSM compaction checks passed");
}
