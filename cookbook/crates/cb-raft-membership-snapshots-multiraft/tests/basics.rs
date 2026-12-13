use raft_membership_snapshots_multiraft::cluster::*;
use raft_membership_snapshots_multiraft::node::*;

fn settle(c: &mut Cluster) {
    assert!(c.run_until(600, |c| c.all_led()), "no leader: {:?}", c.violations);
}

#[test]
fn a_cluster_elects_and_replicates() {
    let mut c = Cluster::new(1, &[1, 2, 3], &[1, 2, 3], Opts::default());
    settle(&mut c);
    for k in 0..30 {
        assert_eq!(c.put(k, k + 100), PutResult::Acked);
    }
    c.run(50);
    assert!(c.violations.is_empty(), "{:?}", c.violations);
    // every replica applied the same thing
    for id in 1..=3 {
        let n = c.node(id, 1).unwrap();
        assert_eq!(n.sm.data.len(), 30, "store {id}");
    }
    // 30 puts passed the threshold of 16, so logs were compacted
    assert!(c.node(1, 1).unwrap().snapshots_taken >= 1);
}

#[test]
fn a_crashed_follower_catches_up_from_a_snapshot() {
    let mut c = Cluster::new(2, &[1, 2, 3], &[1, 2, 3], Opts::default());
    settle(&mut c);
    let l = c.leader_of(1).unwrap();
    let victim = (1..=3).find(|i| *i != l).unwrap();
    c.crash(victim);
    for k in 0..60 {
        assert_eq!(c.put(k, k), PutResult::Acked);
    }
    let before = c.stats.snapshot_messages;
    c.restart(victim);
    assert!(c.run_until(400, |c| c.node(victim, 1).unwrap().sm.data.len() == 60));
    assert!(c.stats.snapshot_messages > before, "the log was compacted, so a snapshot had to be sent");
    assert!(c.node(victim, 1).unwrap().snapshots_installed >= 1);
    assert!(c.violations.is_empty(), "{:?}", c.violations);
}

#[test]
fn a_whole_cluster_is_replaced_one_joint_change_at_a_time() {
    let mut c = Cluster::new(3, &[1, 2, 3, 4, 5, 6], &[1, 2, 3], Opts::default());
    settle(&mut c);
    for k in 0..20 {
        assert_eq!(c.put(k, k), PutResult::Acked);
    }
    assert!(c.change_config(1, &[4, 5, 6]), "{:?}", c.violations);
    c.run(100);
    assert!(c.all_led());
    let l = c.leader_of(1).unwrap();
    assert!([4, 5, 6].contains(&l), "leader is {l}");
    for k in 20..30 {
        assert_eq!(c.put(k, k), PutResult::Acked);
    }
    // the old stores dropped the group once they applied the new configuration, or never heard of it
    assert_eq!(c.get(5), Some(5));
    assert_eq!(c.get(25), Some(25));
    assert!(c.violations.is_empty(), "{:?}", c.violations);
}
