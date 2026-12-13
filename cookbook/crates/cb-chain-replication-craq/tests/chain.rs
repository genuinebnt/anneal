use chain_replication_craq::Rng;
use chain_replication_craq::check::{Kind, Op, check_linearizable};
use chain_replication_craq::cluster::{Cluster, Mode};

fn w(key: u64, val: u64, inv: u64, resp: Option<u64>) -> Op {
    Op { key, kind: Kind::Write(val), inv, resp, result: None }
}
fn r(key: u64, got: Option<u64>, inv: u64, resp: u64) -> Op {
    Op { key, kind: Kind::Read, inv, resp: Some(resp), result: Some(got) }
}

// ---- the checker itself: it must reject what it should, or the protocol tests prove nothing -----------------------------------------

#[test]
fn checker_accepts_sequential_and_overlapping_histories() {
    // w(1) then read 1
    assert!(check_linearizable(&[w(0, 1, 1, Some(2)), r(0, Some(1), 3, 4)]).is_ok());
    // a read overlapping a write may see either value
    assert!(check_linearizable(&[w(0, 1, 1, Some(10)), r(0, None, 2, 3)]).is_ok());
    assert!(check_linearizable(&[w(0, 1, 1, Some(10)), r(0, Some(1), 2, 3)]).is_ok());
}

#[test]
fn checker_rejects_stale_reads() {
    // the write finished before the read began, yet the read saw nothing
    assert!(check_linearizable(&[w(0, 1, 1, Some(2)), r(0, None, 3, 4)]).is_err());
    // two writes in real-time order; reading the first afterwards
    assert!(check_linearizable(&[w(0, 1, 1, Some(2)), w(0, 2, 3, Some(4)), r(0, Some(1), 5, 6)]).is_err());
}

#[test]
fn checker_rejects_new_then_old() {
    // read A (during the write) sees the new value and finishes; read B starts after A and sees the old one
    let h = [w(0, 1, 1, Some(20)), r(0, Some(1), 2, 3), r(0, None, 4, 5)];
    assert_eq!(check_linearizable(&h), Err(0));
}

#[test]
fn checker_treats_an_unfinished_write_as_optional() {
    assert!(check_linearizable(&[w(0, 1, 1, None), r(0, Some(1), 2, 3)]).is_ok());
    assert!(check_linearizable(&[w(0, 1, 1, None), r(0, None, 2, 3)]).is_ok());
    // but once seen it stays seen
    assert!(check_linearizable(&[w(0, 1, 1, None), r(0, Some(1), 2, 3), r(0, None, 4, 5)]).is_err());
}

#[test]
fn checker_keeps_keys_independent() {
    let h = [w(0, 1, 1, Some(2)), r(1, None, 3, 4), r(0, Some(1), 5, 6)];
    assert!(check_linearizable(&h).is_ok());
}

// ---- the protocol -------------------------------------------------------------------------------------------------------------------

#[test]
fn a_write_reaches_every_node_and_is_clean_after_the_acks() {
    let mut c = Cluster::new(4, Mode::Craq, 1);
    c.write(7, 100);
    c.run_until_idle();
    for (_, v, clean) in c.view(7) {
        assert_eq!(v, Some(100));
        assert!(clean);
    }
    assert!(c.history[0].resp.is_some());
}

#[test]
fn nodes_are_dirty_while_the_write_is_in_flight() {
    let mut c = Cluster::new(4, Mode::Craq, 1);
    c.write(7, 100);
    // client -> head, head -> n1, n1 -> n2
    c.step();
    c.step();
    c.step();
    let v = c.view(7);
    assert_eq!(v[0], (0, Some(100), false), "the head has it and does not know it committed");
    assert_eq!(v[1], (1, Some(100), false));
    assert_eq!(v[2], (2, Some(100), false));
    assert_eq!(v[3], (3, None, true), "the tail has not seen it");
    assert!(c.history[0].resp.is_none());
}

#[test]
fn a_craq_read_at_a_dirty_node_returns_the_committed_value_not_its_own() {
    let mut c = Cluster::new(3, Mode::Craq, 1);
    c.write(1, 10);
    c.run_until_idle();
    c.write(1, 20);
    c.step(); // client -> head
    c.step(); // head -> n1: head and n1 are dirty with 20, tail still has 10
    let op = c.read(1, 0);
    // deliver only what the read needs: client -> head, head -> tail (query), tail -> head (reply)
    for _ in 0..100 {
        if c.history[op].resp.is_some() {
            break;
        }
        c.step();
    }
    assert!(c.stats.version_queries >= 1, "the head was dirty, so it had to ask the tail");
    let got = c.history[op].result.unwrap();
    assert!(got == Some(10) || got == Some(20));
    c.run_until_idle();
    assert!(check_linearizable(&c.history).is_ok());
}

#[test]
fn clean_reads_cost_no_messages_to_the_tail() {
    let mut c = Cluster::new(5, Mode::Craq, 2);
    c.write(3, 1);
    c.run_until_idle();
    for i in 0..5 {
        c.read(3, i);
    }
    c.run_until_idle();
    assert_eq!(c.stats.version_queries, 0);
    assert_eq!(c.stats.reads_served, vec![1, 1, 1, 1, 1]);
}

#[test]
fn classic_serves_every_read_at_the_tail() {
    let mut c = Cluster::new(5, Mode::Classic, 2);
    c.write(3, 1);
    c.run_until_idle();
    for i in 0..10 {
        c.read(3, i);
    }
    c.run_until_idle();
    assert_eq!(c.stats.reads_served, vec![0, 0, 0, 0, 10]);
}

fn workload(seed: u64, mode: Mode, nodes: usize, faults: bool) -> Cluster {
    let mut rng = Rng(seed);
    let mut c = Cluster::new(nodes, mode, seed.wrapping_mul(31) + 7);
    let mut next_val = 1;
    let mut ops = 0;
    let mut joins = 0;
    while ops < 36 {
        match rng.below(10) {
            0..=2 => {
                c.write(rng.next_u64() % 2, next_val);
                next_val += 1;
                ops += 1;
            }
            3..=6 => {
                let at = rng.below(8);
                c.read(rng.next_u64() % 2, at);
                ops += 1;
            }
            7 if faults && c.chain.len() > 1 && rng.below(6) == 0 => {
                let f = c.chain[rng.below(c.chain.len())];
                c.fail(f);
            }
            8 if faults && joins < 2 && rng.below(6) == 0 => {
                c.join();
                joins += 1;
            }
            _ => {
                for _ in 0..1 + rng.below(4) {
                    c.step();
                }
            }
        }
    }
    c.run_until_idle();
    c
}

#[test]
fn craq_is_linearizable_without_failures() {
    for seed in 1..=120 {
        let c = workload(seed, Mode::Craq, 4, false);
        assert!(check_linearizable(&c.history).is_ok(), "seed {seed}");
        assert!(c.history.iter().all(|o| o.resp.is_some()), "without failures everything completes (seed {seed})");
    }
}

#[test]
fn classic_is_linearizable_without_failures() {
    for seed in 1..=100 {
        let c = workload(seed, Mode::Classic, 4, false);
        assert!(check_linearizable(&c.history).is_ok(), "seed {seed}");
    }
}

#[test]
fn craq_is_linearizable_through_failures_and_joins() {
    let mut faulted = 0;
    for seed in 1..=300 {
        let c = workload(seed, Mode::Craq, 5, true);
        faulted += (c.chain.len() != 5) as u32;
        assert!(check_linearizable(&c.history).is_ok(), "seed {seed}");
    }
    assert!(faulted > 50, "the workload should actually reconfigure the chain");
}

#[test]
fn classic_is_linearizable_through_failures_and_joins() {
    for seed in 1..=150 {
        let c = workload(seed, Mode::Classic, 5, true);
        assert!(check_linearizable(&c.history).is_ok(), "seed {seed}");
    }
}

#[test]
fn local_dirty_reads_are_caught_by_the_checker() {
    let mut violations = 0;
    for seed in 1..=400 {
        let c = workload(seed, Mode::DirtyLocal, 4, false);
        violations += check_linearizable(&c.history).is_err() as u32;
    }
    assert!(violations > 0, "reading uncommitted versions must break linearizability on some schedule");
}

#[test]
fn every_surviving_replica_ends_identical() {
    for seed in 1..=200 {
        let c = workload(seed, Mode::Craq, 5, true);
        for key in 0..2 {
            let v = c.view(key);
            assert!(v.iter().all(|x| x.2), "uncommitted versions left after quiescence (seed {seed})");
            assert!(v.iter().all(|x| x.1 == v[0].1), "replicas disagree on key {key} (seed {seed}): {v:?}");
        }
    }
}

#[test]
fn losing_the_tail_commits_what_its_predecessor_held() {
    let mut c = Cluster::new(3, Mode::Craq, 4);
    c.write(5, 55);
    c.step(); // client -> head
    c.step(); // head -> n1
    c.step(); // n1 -> n2 (tail): the tail commits... take the tail away first instead
    let t = c.tail();
    // a fresh write that only reached n1
    let op2 = c.write(5, 66);
    c.step();
    c.step();
    c.fail(t);
    c.run_until_idle();
    assert_eq!(c.chain, vec![0, 1]);
    assert_eq!(c.tail_value(5), Some(66));
    assert!(c.history[op2].resp.is_some(), "the new tail commits the write it already held");
    assert!(check_linearizable(&c.history).is_ok());
}

#[test]
fn losing_a_middle_node_is_repaired_by_resending() {
    let mut c = Cluster::new(4, Mode::Craq, 9);
    c.write(1, 11);
    c.step(); // client -> head
    c.step(); // head -> n1
    c.fail(1); // n1 dies holding the write; n0 must resend it to n2
    c.run_until_idle();
    assert_eq!(c.chain, vec![0, 2, 3]);
    for (_, v, clean) in c.view(1) {
        assert_eq!(v, Some(11));
        assert!(clean);
    }
    assert!(c.history[0].resp.is_some());
}

#[test]
fn a_lost_acknowledgement_is_regenerated() {
    // chain 0-1-2-3. The write commits at 3, node 2 learns it, and the acknowledgement it sent toward node 1 is lost when node 1 dies.
    // Node 0 still holds the version as dirty; it resends it to node 2, which must answer with the acknowledgement again.
    let mut c = Cluster::new(4, Mode::Craq, 3);
    c.write(1, 11);
    assert!(c.deliver(None, 0) && c.deliver(Some(0), 1) && c.deliver(Some(1), 2) && c.deliver(Some(2), 3));
    assert!(c.deliver(Some(3), 2), "node 2 receives the acknowledgement and is clean");
    assert_eq!(c.view(1)[2], (2, Some(11), true));
    assert_eq!(c.view(1)[0], (0, Some(11), false));
    c.fail(1);
    c.run_until_idle();
    for (_, v, clean) in c.view(1) {
        assert_eq!(v, Some(11));
        assert!(clean, "the head must learn the version is committed even though the acknowledgement path broke");
    }
}

#[test]
fn a_read_waiting_for_a_failed_tail_is_asked_again() {
    let mut c = Cluster::new(3, Mode::Craq, 8);
    c.write(1, 20);
    assert!(c.deliver(None, 0) && c.deliver(Some(0), 1)); // dirty at 0 and 1; the tail has not seen it
    let op = c.read(1, 0);
    assert!(c.deliver(None, 0)); // node 0 is dirty: it queries the tail
    assert_eq!(c.stats.version_queries, 1);
    c.fail(2); // the tail dies with the query in flight
    c.run_until_idle();
    assert!(c.history[op].resp.is_some(), "the query must be re-sent to the new tail");
    assert!(check_linearizable(&c.history).is_ok());
}

#[test]
fn losing_the_head_loses_only_writes_the_head_alone_held() {
    let mut c = Cluster::new(3, Mode::Craq, 5);
    let op = c.write(2, 22); // still in flight to the head
    c.fail(0);
    c.run_until_idle();
    assert!(c.history[op].resp.is_none(), "the client's write was lost with the head; the client would retry");
    let op2 = c.write(2, 23);
    c.run_until_idle();
    assert!(c.history[op2].resp.is_some());
    assert_eq!(c.head(), 1);
    assert_eq!(c.tail_value(2), Some(23));
}

#[test]
fn a_joined_node_serves_reads_and_receives_new_writes() {
    let mut c = Cluster::new(2, Mode::Craq, 6);
    c.write(1, 1);
    c.run_until_idle();
    let n = c.join();
    assert_eq!(c.tail(), n);
    c.write(1, 2);
    c.run_until_idle();
    for (_, v, clean) in c.view(1) {
        assert_eq!(v, Some(2));
        assert!(clean);
    }
    let op = c.read(1, 2);
    c.run_until_idle();
    assert_eq!(c.history[op].result, Some(Some(2)));
}
