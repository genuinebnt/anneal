//! The experiments the binary runs and the tests assert on. Each builds a cluster, plays a schedule and returns it, so the
//! caller can look at the violations the checker recorded.

use crate::cluster::*;
use crate::node::*;
use crate::types::*;

pub fn settle(c: &mut Cluster) {
    assert!(c.run_until(800, |c| c.all_led()), "no leader elected: {:?}", c.violations);
}

/// The schedule that breaks "switch straight to the new configuration". Old voters are {1,2,3}; the new set is {3,4,5}.
/// Store 3 leads and is cut off from {1,2} just as it appends the new configuration. Under the direct switch, 3 only
/// needs {3,4,5} (all of it reachable) to commit, while {1,2} is still a majority of the OLD configuration and elects its
/// own leader. Two leaders now commit different entries at the same index. A joint configuration needs a majority of
/// {1,2,3} as well, which 3 cannot get, so nothing commits on its side.
pub fn disjoint_majorities(opts: Opts) -> Cluster {
    let mut c = Cluster::new(7, &[1, 2, 3, 4, 5], &[1, 2, 3], opts);
    settle(&mut c);
    c.campaign(3, 1);
    assert!(c.run_until(200, |c| c.leader_of(1) == Some(3) && c.all_led()));
    c.partition(&[&[1, 2]]);
    // 3 introduces the new members and the new configuration
    c.node_mut(3, 1).unwrap().add_learner(4);
    c.node_mut(3, 1).unwrap().add_learner(5);
    c.run(30);
    c.raw_config(3, 1, &[3, 4, 5]);
    c.run(60);
    // each side now accepts a client write for the same key
    let on_3 = c.put_to(1, 3, 1, 111);
    let l12 = c.run_until(400, |c| matches!(c.leader_of(1), Some(1) | Some(2)));
    let _ = l12;
    let other = [1, 2].into_iter().find(|i| c.node(*i, 1).is_some_and(|n| n.role == Role::Leader));
    let on_12 = other.map(|l| c.put_to(1, l, 1, 222));
    c.ledger = Ledger::default();
    let _ = (on_3, on_12);
    // Stop here: reconnecting the sides would make one of them overwrite committed entries, which the node refuses to do
    // (it panics), and by now the checker has already seen both sides commit.
    c
}

/// Remove a node that cannot hear the cluster, let it campaign for a long time, reconnect it, and report the leader's term
/// before and after. With leader stickiness the term does not move; without it, the stranger's high term deposes the leader.
pub fn removed_node_returns(opts: Opts) -> (Cluster, u64, u64) {
    let mut c = Cluster::new(11, &[1, 2, 3], &[1, 2, 3], opts);
    settle(&mut c);
    let l = c.leader_of(1).unwrap();
    let victim = (1..=3).find(|i| *i != l).unwrap();
    let rest: Vec<NodeId> = (1..=3).filter(|i| *i != victim).collect();
    c.partition(&[&[victim]]);
    assert!(c.change_config(1, &rest));
    c.run(400); // the victim times out again and again, its term climbing
    let before = c.node(c.leader_of(1).unwrap(), 1).unwrap().term;
    c.heal();
    c.run(300);
    let after = c.leader_of(1).map_or(0, |l| c.node(l, 1).unwrap().term);
    (c, before, after)
}

/// A range split while a client holds an old routing table, and a replica that was down for the split.
pub fn split_with_stale_client() -> (Cluster, PutResult, PutResult) {
    let mut c = Cluster::new(5, &[1, 2, 3], &[1, 2, 3], Opts::default());
    settle(&mut c);
    for k in 0..40 {
        assert_eq!(c.put(k, k), PutResult::Acked);
    }
    let right = c.split(1, 20).expect("the split commits");
    c.run_until(400, |c| c.all_led() && c.ranges().contains(&right));
    let old_leader = c.leader_of(1).unwrap();
    // a stale client still believes range 1 owns key 30
    let stale = c.put_to(1, old_leader, 30, 9999);
    c.run(30);
    let routed = c.put(30, 31);
    (c, stale, routed)
}

/// Random writes, crashes, partitions, splits and membership changes, then heal and check that nothing acknowledged is lost.
pub fn chaos(seed: u64, rounds: u32, opts: Opts) -> Cluster {
    let stores: Vec<NodeId> = (1..=6).collect();
    let mut c = Cluster::new(seed, &stores, &[1, 2, 3], opts);
    c.drop_pct = 3;
    settle(&mut c);
    let mut rng = Rng::new(seed ^ 0xabcdef);
    let mut down: Option<(NodeId, u64)> = None;
    for _ in 0..rounds {
        if let Some((id, until)) = down
            && c.now >= until {
                c.restart(id);
                down = None;
            }
        match rng.range(0, 100) {
            0..=69 => {
                let key = rng.range(0, 400);
                let val = c.fresh_value();
                c.put(key, val);
            }
            70..=76 if down.is_none() => {
                let id = rng.range(1, 7) as NodeId;
                c.crash(id);
                down = Some((id, c.now + rng.range(20, 120)));
            }
            77..=82 => {
                let id = rng.range(1, 7) as NodeId;
                c.partition(&[&[id]]);
                c.run(rng.range(10, 80));
                c.heal();
            }
            83..=88 => {
                let ranges: Vec<_> = c.layout();
                if ranges.is_empty() {
                    continue;
                }
                let (r, lo, hi) = ranges[rng.range(0, ranges.len() as u64) as usize];
                let hi = hi.min(400);
                if hi > lo + 2 {
                    let at = rng.range(lo + 1, hi);
                    c.split(r, at);
                }
            }
            89..=95 => {
                let ranges: Vec<_> = c.layout();
                if ranges.is_empty() {
                    continue;
                }
                let (r, _, _) = ranges[rng.range(0, ranges.len() as u64) as usize];
                let Some(l) = c.leader_of(r) else { continue };
                let cur: Vec<NodeId> = c.node(l, r).unwrap().config().voters.into_iter().collect();
                if cur.is_empty() {
                    continue;
                }
                let out = cur[rng.range(0, cur.len() as u64) as usize];
                let incoming: Vec<NodeId> = stores.iter().copied().filter(|s| !cur.contains(s)).collect();
                if incoming.is_empty() {
                    continue;
                }
                let inn = incoming[rng.range(0, incoming.len() as u64) as usize];
                let mut new: Vec<NodeId> = cur.iter().copied().filter(|s| *s != out).collect();
                new.push(inn);
                c.change_config(r, &new);
            }
            _ => c.run(rng.range(1, 30)),
        }
    }
    if let Some((id, _)) = down {
        c.restart(id);
    }
    c.heal();
    c.drop_pct = 0;
    c.run(600);
    c
}
