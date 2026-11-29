//! The public API, used the way a reader would use it: ask each flavour what it must log, and run the 3PC model by
//! hand.

use two_phase_commit::{Dec, Flavour, NP, S3, terminate, three_pc};

#[test]
fn presumed_abort_makes_an_abort_free_for_the_coordinator() {
    assert!(!Flavour::PresumedAbort.coord_forces(Dec::Abort));
    assert!(Flavour::PresumedAbort.coord_forces(Dec::Commit));
    assert!(
        !Flavour::PresumedAbort.needs_ack(Dec::Abort),
        "nobody waits for acks of an abort"
    );
    assert_eq!(Flavour::PresumedAbort.presumption(), Dec::Abort);
}

#[test]
fn presumed_commit_skips_the_acks_of_a_commit() {
    assert!(!Flavour::PresumedCommit.needs_ack(Dec::Commit));
    assert!(!Flavour::PresumedCommit.part_forces(Dec::Commit));
    assert_eq!(Flavour::PresumedCommit.presumption(), Dec::Commit);
    assert!(Flavour::Basic.part_forces(Dec::Commit) && Flavour::Basic.part_forces(Dec::Abort));
}

#[test]
fn three_pc_after_one_pre_commit_reaches_commit() {
    let mut st = three_pc([true; NP], NP + 1); // every CanCommit sent, then one PreCommit
    assert_eq!(st, [S3::PreCommitted, S3::Uncertain, S3::Uncertain]);
    assert_eq!(terminate(&[0, 1, 2], &mut st), Dec::Commit);
    assert_eq!(st, [S3::Committed; NP]);
}
