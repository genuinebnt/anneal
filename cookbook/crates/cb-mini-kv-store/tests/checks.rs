//! Every self-check of the capstone, one test each. The checks live in `src/checks/`, because the binary runs them
//! too. Each test gets a temporary folder with its own name, since the tests of one run share a process id.

use mini_kv_store::checks::{self, TempDir};

fn folder(tag: &str) -> TempDir {
    TempDir::new(&format!("kv_check_{tag}")).expect("create a temporary folder")
}

#[test]
fn the_demo_session_recovers_and_compacts() {
    let tmp = folder("demo");
    let line = checks::demo(tmp.path()).unwrap();
    assert_eq!(
        line,
        "demo: 2 tables -> 1 after compaction; recovered unflushed write from the WAL"
    );
}

#[test]
fn a_zero_filled_log_tail_is_cut_off() {
    checks::check_zero_filled_tail(folder("zero_tail").path()).unwrap();
}

#[test]
fn a_failed_delete_during_compaction_loses_nothing() {
    checks::check_failed_delete(folder("failed_delete").path()).unwrap();
}

#[test]
fn a_half_written_append_does_not_hide_later_writes() {
    checks::check_partial_append(folder("partial_append").path()).unwrap();
}

#[test]
fn a_reversed_scan_is_empty() {
    checks::check_reversed_scan(folder("reversed_scan").path()).unwrap();
}

#[test]
fn the_directory_is_synced_in_the_right_order() {
    checks::check_directory_syncs(folder("dir_sync").path()).unwrap();
}

#[test]
fn bad_index_offsets_are_refused() {
    checks::check_bad_index_offsets(folder("bad_index").path()).unwrap();
}

#[test]
fn a_failed_automatic_flush_does_not_fail_the_write() {
    checks::check_failed_auto_flush(folder("auto_flush").path()).unwrap();
}

#[test]
fn the_merge_keeps_the_newest_version() {
    checks::check_merge();
}

#[test]
fn a_damaged_table_is_refused_on_open() {
    checks::check_corrupt_table(folder("corrupt").path()).unwrap();
}

#[test]
fn the_model_test_agrees_with_a_btreemap() {
    let lines = checks::check_models(folder("models").path()).unwrap();
    assert!(lines[0].starts_with("model test: 3 seeds x 7000 ops OK"));
    assert!(lines[1].starts_with("bloom false-positive rate"));
}
