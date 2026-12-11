//! Each buggy protocol fails under the explorer, for the reason its missing call predicts; each fixed one passes.

use crash_consistency_fault_fs::protocols::{Append, Replace, append_trace, check_append, check_replace, replace_trace};
use crash_consistency_fault_fs::{Config, Model, explore};

fn replace(v: Replace, model: Model) -> crash_consistency_fault_fs::Report {
    explore(&replace_trace(v), &Config { model, ..Config::default() }, check_replace)
}

fn append(v: Append, model: Model, sector: usize) -> crash_consistency_fault_fs::Report {
    explore(&append_trace(v), &Config { model, sector, ..Config::default() }, check_append)
}

#[test]
fn overwriting_in_place_can_leave_an_empty_or_torn_file() {
    let r = replace(Replace::InPlace, Model::Strict);
    assert!(r.failure_count > 0, "{r:?}");
    let msg = &r.failures[0].message;
    assert!(msg.contains("no version ever written") || msg.contains("gone"), "{msg}");
}

#[test]
fn rename_without_fsync_exposes_a_zero_length_file_but_only_if_the_disk_may_reorder() {
    let strict = replace(Replace::RenameNoSync, Model::Strict);
    assert!(strict.failure_count > 0, "the rename can reach the disk before the data");
    assert!(strict.failures[0].lost.iter().any(|l| l.contains("write")), "the lost operation is the data write: {:?}", strict.failures[0]);
    let ordered = replace(Replace::RenameNoSync, Model::Ordered);
    assert_eq!(ordered.failure_count, 0, "an in-order filesystem hides the bug: {ordered:?}");
}

#[test]
fn fsync_before_rename_is_atomic_but_not_durable_without_a_directory_sync() {
    let r = replace(Replace::SyncThenRename, Model::Strict);
    assert_eq!(r.failure_count, 0, "never a torn or empty file: {r:?}");
    assert!(r.durability_losses > 0, "an acknowledged version can vanish with the unsynced rename");
}

#[test]
fn the_full_replace_protocol_is_atomic_and_durable() {
    let r = replace(Replace::SyncRenameSyncDir, Model::Strict);
    assert!(r.clean(), "{r:?}");
    assert!(r.states_checked > 10, "{}", r.states_checked);
}

#[test]
fn a_log_that_is_never_synced_loses_acknowledged_records_but_stays_a_prefix() {
    let r = append(Append::NoSync, Model::Strict, 512);
    assert_eq!(r.failure_count, 0, "the checksum framing keeps recovery a prefix: {r:?}");
    assert!(r.durability_losses > 0);
}

#[test]
fn a_synced_log_in_an_unsynced_directory_can_vanish_entirely() {
    let r = append(Append::SyncFileOnly, Model::Strict, 512);
    assert_eq!(r.failure_count, 0);
    let loss = r.first_loss.expect("a durability loss");
    assert!(loss.lost.iter().any(|l| l.starts_with("create")), "the create was never made durable: {loss:?}");
}

#[test]
fn syncing_the_file_and_the_directory_makes_the_log_durable_even_with_tiny_sectors() {
    for sector in [512, 8, 1] {
        let r = append(Append::SyncBoth, Model::Strict, sector);
        assert!(r.clean(), "sector {sector}: {r:?}");
    }
}
