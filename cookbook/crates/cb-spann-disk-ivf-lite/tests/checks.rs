//! Every self-check of the old single file.
//!
//! The binary threads ONE seeded generator through the three experiments, and the pruning checks assert signs that
//! hold for that exact data. So a test cannot start a fresh generator for experiment 2 or 3. The first test runs
//! experiment 1 alone (it comes first, so its data is the binary's). The second replays the binary's whole run, which
//! covers the pruning and main-comparison checks, and pins the block counts the binary prints.

use spann_disk_ivf_lite::Rng;
use spann_disk_ivf_lite::checks;

const SEED: u64 = 0x874_874;

#[test]
fn replication_never_lowers_recall_and_helps_boundary_heavy_data() {
    checks::replication_studies(&mut Rng::new(SEED));
}

#[test]
fn the_binary_run_prunes_as_documented_reads_these_blocks_and_reaches_recall_095() {
    let mut rng = Rng::new(SEED);
    checks::replication_studies(&mut rng);
    checks::pruning_studies(&mut rng);
    let (packed, aligned) = checks::main_comparison(&mut rng);
    assert_eq!(
        (packed, aligned),
        (9029, 8369),
        "blocks read for nprobe=8 over 150 queries"
    );
}
