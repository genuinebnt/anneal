//! Three-phase commit as a state model: the coordinator's sends in order, a crash-stop after any of them, and the
//! termination protocol the surviving participants run. It never blocks on a crash, but a partition splits it.

use crate::NP;
use crate::log::Dec;

/// A 3PC participant's state.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum S3 {
    Init,
    Uncertain,
    PreCommitted,
    Committed,
    Aborted,
}

/// The termination protocol among the participants of ONE connected group that lost the coordinator:
/// any Committed => commit, any Aborted => abort, any PreCommitted => commit (after re-sending pre-commit), else abort.
pub fn terminate(group: &[usize], st: &mut [S3]) -> Dec {
    let d = if group.iter().any(|&i| st[i] == S3::Committed) {
        Dec::Commit
    } else if group.iter().any(|&i| st[i] == S3::Aborted) {
        Dec::Abort
    } else if group.iter().any(|&i| st[i] == S3::PreCommitted) {
        Dec::Commit
    } else {
        Dec::Abort
    };
    for &i in group {
        st[i] = if d == Dec::Commit {
            S3::Committed
        } else {
            S3::Aborted
        };
    }
    d
}

/// The coordinator's sends in order: [CanCommit x N] then ([PreCommit x N] [DoCommit x N]) or (Abort x N) after a NO.
/// It crash-stops after `crash_after` sends; each send moves one participant to its new state.
pub fn three_pc(votes: [bool; NP], crash_after: usize) -> [S3; NP] {
    let mut plan: Vec<(usize, S3)> = (0..NP)
        .map(|i| (i, if votes[i] { S3::Uncertain } else { S3::Aborted }))
        .collect();
    if votes.iter().all(|&v| v) {
        plan.extend((0..NP).map(|i| (i, S3::PreCommitted)));
        plan.extend((0..NP).map(|i| (i, S3::Committed)));
    } else {
        plan.extend((0..NP).map(|i| (i, S3::Aborted)));
    }
    let mut st = [S3::Init; NP];
    for &(i, new) in plan.iter().take(crash_after) {
        st[i] = new;
    }
    st
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_crash_before_any_send_leaves_everyone_in_init_and_they_abort() {
        let mut st = three_pc([true; NP], 0);
        assert_eq!(st, [S3::Init; NP]);
        assert_eq!(terminate(&[0, 1, 2], &mut st), Dec::Abort);
    }

    #[test]
    fn one_committed_participant_decides_for_the_group() {
        let mut st = [S3::Uncertain, S3::Committed, S3::Uncertain];
        assert_eq!(terminate(&[0, 1, 2], &mut st), Dec::Commit);
    }
}
