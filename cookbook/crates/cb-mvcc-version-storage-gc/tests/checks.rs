//! Every self-check, one test each. The checks live in `src/checks/`, because the binary runs them too and prints what
//! they return.

use mvcc_version_storage_gc::checks;

#[test]
fn visibility_read_your_writes_and_a_pinned_watermark() {
    let lines = checks::check_scripted();
    assert!(lines.last().unwrap().ends_with("2 versions remain"));
}

#[test]
fn every_combination_matches_the_oracle_on_random_histories() {
    let lines = checks::check_random_histories();
    assert!(lines[1].starts_with("   32000 runs ok"));
}

#[test]
fn the_storage_table_shows_where_each_scheme_pays() {
    let lines = checks::check_perf_table();
    // a title, a header, 4 storages x 4 GC modes, then the index table: title, header, three rows, a note
    assert_eq!(lines.len(), 2 + 16 + 6);
}
