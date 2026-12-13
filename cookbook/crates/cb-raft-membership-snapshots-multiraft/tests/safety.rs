use raft_membership_snapshots_multiraft::cluster::*;
use raft_membership_snapshots_multiraft::node::*;
use raft_membership_snapshots_multiraft::scenarios::*;

#[test]
fn switching_straight_to_the_new_set_lets_two_leaders_commit() {
    let c = disjoint_majorities(Opts { joint: false, ..Opts::default() });
    assert!(!c.violations.is_empty(), "the checker should have caught the disjoint majorities");
    println!("{:#?}", c.violations);
}

#[test]
fn joint_consensus_survives_the_same_schedule() {
    let c = disjoint_majorities(Opts::default());
    assert!(c.violations.is_empty(), "{:#?}", c.violations);
}

#[test]
fn a_removed_node_cannot_depose_the_leader_with_stickiness() {
    let (c, before, after) = removed_node_returns(Opts::default());
    assert!(c.violations.is_empty(), "{:#?}", c.violations);
    assert_eq!(before, after, "term moved from {before} to {after}");
}

#[test]
fn without_stickiness_it_can() {
    let (_, before, after) = removed_node_returns(Opts { sticky: false, ..Opts::default() });
    // 0 means the cluster had no leader at that moment: the stranger keeps knocking every leader over.
    assert!(after == 0 || after > before + 5, "term {before} -> {after}");
}

#[test]
fn a_stale_write_is_refused_where_every_replica_agrees() {
    let (c, stale, routed) = split_with_stale_client();
    assert_eq!(stale, PutResult::WrongRange);
    assert_eq!(routed, PutResult::Acked);
    assert_eq!(c.get(30), Some(31));
    assert!(c.violations.is_empty(), "{:#?}", c.violations);
    let layout = c.layout();
    assert_eq!(layout.len(), 2);
    assert_eq!((layout[0].1, layout[0].2), (0, 20));
    assert_eq!(layout[1].1, 20);
}
