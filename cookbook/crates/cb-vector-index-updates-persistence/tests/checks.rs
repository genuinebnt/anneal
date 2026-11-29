//! Every self-check of the old single file, one test each. The checks live in `src/checks/`, because the binary runs
//! them too and prints their reports. Each part seeds its own generator, so a test runs exactly what the binary runs.

use vector_index_updates_persistence::checks;

#[test]
fn part_a_tombstone_repair_and_rebuild_keep_recall_and_never_return_a_deleted_id() {
    checks::part_a_delete_strategies();
}

#[test]
fn part_b_compaction_restart_and_the_segment_format() {
    checks::part_b_large_scenario();
}

#[test]
fn part_c_random_sequences_with_crashes_match_the_oracle() {
    checks::part_c_model_test();
}

#[test]
fn part_d_readers_never_see_a_deleted_or_torn_result_while_a_writer_compacts() {
    for pass in 0..5 {
        checks::part_d_concurrency(pass);
    }
}
