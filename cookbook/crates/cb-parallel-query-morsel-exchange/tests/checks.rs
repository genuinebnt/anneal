//! Every self-check of the recipe, one test each. The checks live in `src/checks/`, because the demo binary runs them
//! too. The measurements are tests as well: they assert that every answer is right, and print timings without
//! asserting them.

use parallel_query_morsel_exchange::checks;

#[test]
fn a_cutoff_past_every_shipdate_keeps_every_row() {
    checks::worked_example();
}

#[test]
fn random_queries_on_1_to_8_workers_match_the_oracle() {
    checks::differential_queries();
}

#[test]
fn exchanges_and_parallel_sorts_match_serial_code() {
    checks::exchange_tests();
}

#[test]
fn the_stealing_dispatcher_processes_every_row_once() {
    checks::stealing_tests();
}

#[test]
fn every_worker_count_gives_the_oracle_answer_at_scale() {
    checks::scaling_tables();
}

#[test]
fn static_dynamic_and_stealing_dispatch_agree_under_skew() {
    checks::skew_table();
}

#[test]
fn big_parallel_sorts_are_right_and_broadcast_moves_fewer_rows() {
    checks::sort_and_exchange_demo();
}
