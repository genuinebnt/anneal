//! Every self-check of the capstone, one test each. The checks live in `src/checks/`, because the demo binary runs
//! them too before it prints its report.

use toy_filesystem::checks;
use toy_filesystem::{FsError, MAX_BLOCKS, MAX_FILE_SIZE};

#[test]
fn features_paths_links_rename_sparse_files_truncate_and_typed_errors() {
    checks::feature_tests();
}

#[test]
fn limits_at_the_direct_indirect_and_double_indirect_boundaries() {
    checks::limits_test();
    assert_eq!(MAX_BLOCKS, 12 + 1024 + 1024 * 1024);
    assert_eq!(MAX_FILE_SIZE, 4_299_210_752);
}

#[test]
fn random_operations_agree_with_the_model_across_fsck_and_remounts() {
    let (ms, mut fs) = checks::model_test(6000);
    assert_eq!((ms.ops, ms.fsck_runs, ms.remounts), (6000, 24, 4));
    assert!(ms.ok > ms.ops / 5);
    let s = checks::summary(&mut fs);
    assert!(s.clean);
    assert!(s.commits > 0 && s.journal_images >= s.commits);
}

#[test]
fn a_crash_at_any_write_boundary_recovers_to_before_or_after() {
    let cs = checks::crash_test(40);
    assert_eq!((cs.sequences, cs.ops), (40, 560));
    assert!(cs.recovered_pre > 0 && cs.recovered_post > 0 && cs.replays > 0);
    assert_eq!(cs.recovered_pre + cs.recovered_post, cs.crash_points);
}

#[test]
fn a_filesystem_on_a_real_file_survives_unmount_and_mount() {
    let (big, image) = checks::persistence_test();
    assert_eq!(big, 150_000);
    assert!(image.ends_with(".img"));
}

#[test]
fn regressions_that_once_failed_stay_fixed() {
    checks::regression_tests();
}

#[test]
fn a_full_device_fails_with_no_space_and_recovers_after_unlink() {
    let (files, err) = checks::enospc_test();
    assert_eq!(err, FsError::NoSpace);
    assert!(files > 0);
}

#[test]
fn fsck_finds_planted_damage_and_repairs_the_simple_problems() {
    assert!(checks::fsck_test() >= 4);
}

#[test]
fn garbage_images_give_errors_never_panics() {
    assert!(checks::garbage_test() <= 300);
}
