//! Every self-check of the recipe, one test each. The checks live in `src/checks/`, because the demo binary runs them
//! too. The compaction counter is per thread, so these tests can run side by side.

use slotted_pages_heap_file::checks;

#[test]
fn a_page_compacts_and_keeps_its_slot_ids() {
    checks::page_demo();
}

#[test]
fn a_grown_tuple_is_forwarded_and_an_overflow_chain_is_recycled() {
    checks::update_demo();
}

#[test]
fn a_flipped_bit_fails_the_checksum_on_both_stores() {
    checks::corruption_demos();
}

#[test]
fn thirty_thousand_random_ops_match_a_hashmap_model() {
    checks::model_check();
}

#[test]
fn the_memory_disk_and_a_real_file_behave_identically() {
    checks::backends_agree();
}

#[test]
fn the_directory_reads_far_less_than_a_linked_list() {
    checks::placement_demo();
}

#[test]
fn deletes_leave_holes_and_growing_tuples_forward() {
    checks::workload_table();
}
