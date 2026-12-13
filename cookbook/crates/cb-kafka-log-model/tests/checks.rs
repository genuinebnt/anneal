//! Every self-check, one test each. The checks live in `src/checks/`, because the binary runs them too and prints
//! what they found.

use kafka_log_model::checks;

#[test]
fn a_key_always_lands_in_the_same_partition() {
    checks::demo_partitioning();
}

#[test]
fn the_idempotent_producer_drops_retried_batches() {
    checks::demo_idempotence();
}

#[test]
fn both_assignors_rebalance_when_a_member_leaves() {
    checks::demo_rebalance();
}

#[test]
fn the_log_compaction_and_replication_models_hold_on_200_seeds() {
    checks::check_log_models();
}

#[test]
fn each_delivery_mode_loses_or_redelivers_as_promised() {
    checks::check_delivery_modes();
}
