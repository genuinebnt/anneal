//! Every self-check of the capstone, one test each. The checks live in `src/checks.rs` and `src/demos.rs`, because
//! the binary runs them too before it prints its report.

use event_sourced_ledger::{checks, demos};

#[test]
fn crc32_gives_the_standard_check_value() {
    checks::check_crc32();
}

#[test]
fn commands_conflict_on_stale_state_and_refuse_reused_ids_and_overflow() {
    checks::check_commands();
}

#[test]
fn the_reactor_delivers_bounces_and_never_pays_twice() {
    checks::check_reactor();
}

#[test]
fn a_reversal_counts_on_its_own_day() {
    checks::check_projection();
}

#[test]
fn the_file_store_cuts_torn_ends_refuses_damage_and_poisons_after_a_failed_write() {
    checks::check_files();
}

#[test]
fn basics_idempotency_undo_time_travel_and_snapshots() {
    demos::demo_basics();
}

#[test]
fn old_events_are_upcast_on_read() {
    demos::demo_upcasting();
}

#[test]
fn a_stale_writer_is_rejected() {
    demos::demo_optimistic_concurrency();
}

#[test]
fn seeded_runs_keep_every_invariant_and_are_deterministic() {
    checks::seeded_runs();
}

#[test]
fn the_file_store_recovers_from_a_crash() {
    demos::demo_crash_recovery(7).expect("the demo's file operations work");
}
