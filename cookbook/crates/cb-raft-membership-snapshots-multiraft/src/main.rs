use raft_membership_snapshots_multiraft::cluster::*;
use raft_membership_snapshots_multiraft::node::*;
use raft_membership_snapshots_multiraft::scenarios::*;

fn main() {
    println!("== 1. replace a whole 3-node cluster, one safe step at a time");
    let mut c = Cluster::new(3, &[1, 2, 3, 4, 5, 6], &[1, 2, 3], Opts::default());
    settle(&mut c);
    for k in 0..20 {
        c.put(k, k);
    }
    assert!(c.change_config(1, &[4, 5, 6]));
    c.run(100);
    let l = c.leader_of(1).unwrap();
    println!("   voters now {:?}, leader store {l}, key 7 = {:?}", c.node(l, 1).unwrap().config().voters, c.get(7));
    assert!(c.violations.is_empty());

    println!("== 2. the schedule that breaks 'switch straight to the new set'");
    let bad = disjoint_majorities(Opts { joint: false, ..Opts::default() });
    let good = disjoint_majorities(Opts::default());
    println!("   direct switch: {} violation(s), first: {}", bad.violations.len(), bad.violations[0]);
    println!("   joint consensus: {} violation(s)", good.violations.len());
    assert!(!bad.violations.is_empty() && good.violations.is_empty());

    println!("== 3. a removed node comes back");
    let (_, b1, a1) = removed_node_returns(Opts::default());
    let (_, b2, a2) = removed_node_returns(Opts { sticky: false, ..Opts::default() });
    println!("   with stickiness   : leader term {b1} -> {a1}");
    println!("   without stickiness: leader term {b2} -> {}", if a2 == 0 { "no leader".to_string() } else { a2.to_string() });
    assert_eq!(b1, a1);

    println!("== 4. a split, and a client with a stale routing table");
    let (c, stale, routed) = split_with_stale_client();
    println!("   ranges {:?}", c.layout());
    println!("   stale write to the old range: {stale:?}; the same key through a fresh lookup: {routed:?}");
    assert_eq!(stale, PutResult::WrongRange);

    println!("== 5. chaos: crashes, partitions, drops, splits and membership changes");
    let (mut msgs, mut snaps, mut splits, mut acked) = (0, 0, 0, 0);
    for seed in 1..=40 {
        let mut c = chaos(seed, 150, Opts::default());
        c.check_log_matching();
        assert!(c.violations.is_empty(), "seed {seed}: {:?}", c.violations);
        assert!(c.all_led(), "seed {seed}: a range has no leader");
        c.verify_ledger().unwrap_or_else(|e| panic!("seed {seed}: {e}"));
        msgs += c.stats.messages;
        snaps += c.stats.snapshot_messages;
        splits += c.layout().len() - 1;
        acked += c.ledger.acked.len();
    }
    println!("   40 seeds: {msgs} messages, {snaps} snapshots sent, {splits} splits, {acked} keys acknowledged, 0 violations");
    println!("all assertions passed");
}
