use raft_membership_snapshots_multiraft::cluster::*;
use raft_membership_snapshots_multiraft::node::*;
use raft_membership_snapshots_multiraft::scenarios::*;
use raft_membership_snapshots_multiraft::types::*;

#[test]
fn a_replica_that_was_down_for_a_split_gets_both_halves_from_snapshots() {
    let mut c = Cluster::new(9, &[1, 2, 3], &[1, 2, 3], Opts::default());
    settle(&mut c);
    let l = c.leader_of(1).unwrap();
    let v = (1..=3).find(|i| *i != l).unwrap();
    c.crash(v);
    for k in 0..10 {
        assert_eq!(c.put(k, k), PutResult::Acked);
    }
    let right = c.split(1, 5).unwrap();
    assert!(c.run_until(400, |c| c.all_led()));
    // enough traffic that both ranges compact past the split
    for round in 0..30 {
        assert_eq!(c.put(round % 5, 1000 + round), PutResult::Acked);
        assert_eq!(c.put(5 + round % 5, 2000 + round), PutResult::Acked);
    }
    c.restart(v);
    assert!(c.run_until(800, |c| c.node(v, right).is_some_and(|n| n.sm.data.len() == 5 && n.snap.index > 0)));
    for r in [1, right] {
        let leader = c.leader_of(r).unwrap();
        assert!(c.run_until(400, |c| c.node(v, r).unwrap().sm == c.node(leader, r).unwrap().sm));
    }
    assert!(c.node(v, 1).unwrap().snapshots_installed >= 1);
    assert!(c.violations.is_empty(), "{:?}", c.violations);
}

#[test]
fn a_range_moves_to_other_stores_while_its_neighbour_stays() {
    let mut c = Cluster::new(4, &[1, 2, 3, 4, 5, 6], &[1, 2, 3], Opts::default());
    settle(&mut c);
    for k in (0..100).step_by(5) {
        assert_eq!(c.put(k, k), PutResult::Acked);
    }
    let right = c.split(1, 50).unwrap();
    assert!(c.run_until(400, |c| c.all_led()));
    assert!(c.change_config(right, &[4, 5, 6]));
    assert!(c.run_until(400, |c| c.all_led()));
    for k in (50..100).step_by(5) {
        assert_eq!(c.get(k), Some(k));
    }
    let l = c.leader_of(right).unwrap();
    assert!([4, 5, 6].contains(&l));
    assert!([1, 2, 3].contains(&c.leader_of(1).unwrap()));
    assert_eq!(c.put(52, 7), PutResult::Acked);
    assert_eq!(c.put(2, 7), PutResult::Acked);
    assert!(c.violations.is_empty(), "{:?}", c.violations);
}

#[test]
fn quorums_in_a_joint_configuration_need_both_majorities() {
    let joint = Config { voters: [3, 4, 5].into(), outgoing: [1, 2, 3].into() };
    assert!(joint.quorum(|i| [1, 3, 4].contains(&i)), "2 of old and 2 of new");
    assert!(!joint.quorum(|i| [3, 4, 5].contains(&i)), "all of new but only 1 of old");
    assert!(!joint.quorum(|i| [1, 2, 3].contains(&i)), "all of old but only 1 of new");
    assert!(!Config::default().quorum(|_| true), "an empty configuration is never a quorum");
    assert!(Config::simple(&[1, 2, 3]).quorum(|i| i != 3));
}

#[test]
fn one_change_at_a_time_and_only_after_committing_in_the_term() {
    let mut c = Cluster::new(8, &[1, 2, 3, 4], &[1, 2, 3], Opts::default());
    settle(&mut c);
    let l = c.leader_of(1).unwrap();
    assert!(c.node_mut(l, 1).unwrap().propose_config(&[1, 2, 3, 4]).is_ok());
    assert!(c.node_mut(l, 1).unwrap().propose_config(&[1, 2]).is_err(), "a change is already in flight");
    let follower = (1..=3).find(|i| *i != l).unwrap();
    assert!(c.node_mut(follower, 1).unwrap().propose_config(&[1]).is_err());
}
