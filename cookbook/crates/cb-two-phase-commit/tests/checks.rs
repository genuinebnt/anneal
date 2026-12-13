//! Every self-check, one test each. The checks live in `src/checks.rs`, because the binary runs them too and prints
//! what they found.

use two_phase_commit::checks;

#[test]
fn each_flavour_costs_the_forces_and_messages_the_table_promises() {
    checks::cost_table();
}

#[test]
fn a_crash_at_every_step_of_every_role_stays_atomic_and_terminates() {
    checks::crash_everywhere();
}

#[test]
fn a_lost_coordinator_blocks_and_cooperative_termination_helps_only_if_someone_knows() {
    checks::blocking_demo();
}

#[test]
fn random_schedules_with_loss_duplication_and_crashes_stay_atomic() {
    checks::random_schedules();
}

#[test]
fn three_pc_never_blocks_on_a_crash_but_splits_on_a_partition() {
    checks::three_pc_part();
}
