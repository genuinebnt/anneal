use calvin_deterministic_transactions::Rng;
use calvin_deterministic_transactions::cluster::Calvin;
use calvin_deterministic_transactions::locks::{LockManager, Mode};
use calvin_deterministic_transactions::replica::{Admission, Replica};
use calvin_deterministic_transactions::txn::{Key, Outcome, Proc, Txn, serial_execute};
use std::collections::BTreeMap;

const KEYS: u64 = 24;

fn initial() -> BTreeMap<Key, i64> {
    (0..KEYS).map(|k| (k, 100)).collect()
}

fn random_txn(r: &mut Rng, id: u64) -> Txn {
    let k = |r: &mut Rng| r.next_u64() % KEYS;
    let proc = match r.below(5) {
        0 => Proc::Put { key: k(r), val: (r.next_u64() % 50) as i64 },
        1 => Proc::Add { key: k(r), delta: (r.next_u64() % 20) as i64 - 10 },
        2 | 3 => {
            let a = k(r);
            let mut b = k(r);
            while b == a {
                b = k(r);
            }
            Proc::Transfer { from: a, to: b, amount: (r.next_u64() % 120) as i64 }
        }
        _ => {
            let n = 1 + r.below(4);
            let srcs: Vec<Key> = (0..n).map(|_| k(r)).collect();
            let dst = k(r);
            Proc::SumInto { srcs, dst }
        }
    };
    Txn::new(id, proc)
}

fn cluster(seed: u64, epochs: usize, per_epoch: usize, sequencers: usize) -> Calvin {
    let mut r = Rng(seed);
    let mut c = Calvin::new(sequencers);
    let mut id = 0;
    for _ in 0..epochs {
        for _ in 0..per_epoch {
            let s = r.below(sequencers);
            c.submit(s, random_txn(&mut r, id));
            id += 1;
        }
        c.seal_epoch();
    }
    c
}

fn replica(parts: usize) -> Replica {
    let mut r = Replica::new(parts);
    r.load(&initial());
    r
}

#[test]
fn every_replica_equals_the_serial_run_of_the_log() {
    for seed in 1..=30u64 {
        let c = cluster(seed, 4, 40, 3);
        let (want, outs) = serial_execute(&c.log, &initial());
        for parts in [1, 2, 3, 5, 8] {
            let mut r = replica(parts);
            r.catch_up(&c, c.epochs(), Admission::LogOrder, seed * 31 + parts as u64).unwrap();
            assert_eq!(r.snapshot(), want, "seed {seed}, {parts} partitions");
            assert_eq!(r.outcomes, outs, "seed {seed}, {parts} partitions");
        }
    }
}

#[test]
fn the_schedule_of_ready_transactions_does_not_matter() {
    let c = cluster(7, 3, 60, 2);
    let mut first: Option<BTreeMap<Key, i64>> = None;
    for sched in 0..40u64 {
        let mut r = replica(4);
        r.catch_up(&c, c.epochs(), Admission::LogOrder, sched).unwrap();
        match &first {
            None => first = Some(r.snapshot()),
            Some(f) => assert_eq!(&r.snapshot(), f, "schedule {sched}"),
        }
    }
}

#[test]
fn money_is_conserved_and_aborts_are_all_or_nothing() {
    let mut r = Rng(5);
    let mut c = Calvin::new(1);
    for id in 0..400 {
        let a = r.next_u64() % 6;
        let b = (a + 1 + r.next_u64() % 5) % 6;
        c.submit(0, Txn::new(id, Proc::Transfer { from: a, to: b, amount: (r.next_u64() % 90) as i64 }));
    }
    c.seal_epoch();
    let init: BTreeMap<Key, i64> = (0..6).map(|k| (k, 50)).collect();
    for parts in [1, 3, 6] {
        let mut rep = Replica::new(parts);
        rep.load(&init);
        rep.catch_up(&c, 1, Admission::LogOrder, 9).unwrap();
        let total: i64 = rep.snapshot().values().sum();
        assert_eq!(total, 300);
        assert!(rep.snapshot().values().all(|&v| v >= 0), "an overdraft slipped through");
        assert!(rep.stats.aborted > 0 && rep.stats.committed > 0);
        assert_eq!(rep.outcomes.len(), 400);
    }
}

#[test]
fn replicas_with_different_partition_counts_and_lag_converge() {
    let c = cluster(11, 6, 30, 4);
    let mut a = replica(2);
    let mut b = replica(7);
    a.catch_up(&c, c.epochs(), Admission::LogOrder, 1).unwrap();
    // b lags, then catches up in two steps
    b.catch_up(&c, 2, Admission::LogOrder, 2).unwrap();
    assert_ne!(a.snapshot(), b.snapshot(), "the test is meaningless if the lagging replica already agrees");
    b.catch_up(&c, c.epochs(), Admission::LogOrder, 3).unwrap();
    assert_eq!(a.snapshot(), b.snapshot());
    assert_eq!(a.outcomes, b.outcomes);
}

#[test]
fn a_new_replica_recovers_by_replaying_the_log() {
    let c = cluster(13, 5, 50, 2);
    let mut live = replica(3);
    live.catch_up(&c, c.epochs(), Admission::LogOrder, 4).unwrap();
    let mut fresh = replica(5);
    fresh.catch_up(&c, c.epochs(), Admission::LogOrder, 99).unwrap();
    assert_eq!(fresh.snapshot(), live.snapshot());
}

#[test]
fn epoch_boundaries_do_not_change_the_result() {
    // the same transactions cut into one epoch or many give the same log, hence the same state
    let mut r = Rng(3);
    let txns: Vec<Txn> = (0..120).map(|i| random_txn(&mut r, i)).collect();
    let mut one = Calvin::new(1);
    let mut many = Calvin::new(1);
    for (i, t) in txns.iter().enumerate() {
        one.submit(0, t.clone());
        many.submit(0, t.clone());
        if i % 7 == 6 {
            many.seal_epoch();
        }
    }
    one.seal_epoch();
    many.seal_epoch();
    let (mut a, mut b) = (replica(4), replica(4));
    a.catch_up(&one, one.epochs(), Admission::LogOrder, 1).unwrap();
    b.catch_up(&many, many.epochs(), Admission::LogOrder, 2).unwrap();
    assert_eq!(a.snapshot(), b.snapshot());
}

#[test]
fn the_log_orders_by_epoch_then_sequencer_then_arrival() {
    let mut c = Calvin::new(3);
    let put = |id| Txn::new(id, Proc::Put { key: id, val: 0 });
    c.submit(2, put(0));
    c.submit(0, put(1));
    c.submit(2, put(2));
    c.submit(1, put(3));
    c.seal_epoch();
    c.submit(1, put(4));
    c.submit(0, put(5));
    c.seal_epoch();
    let ids: Vec<u64> = c.log.iter().map(|t| t.id).collect();
    assert_eq!(ids, vec![1, 3, 0, 2, 5, 4]);
    assert_eq!(c.epoch(0).len(), 4);
    assert_eq!(c.epoch(1).len(), 2);
}

#[test]
fn lock_manager_grants_by_queue_position() {
    let mut lm = LockManager::default();
    assert!(lm.request(0, 1, Mode::S));
    assert!(lm.request(1, 1, Mode::S), "shared locks coexist");
    assert!(!lm.request(2, 1, Mode::X), "an exclusive request waits for the readers");
    assert!(!lm.request(3, 1, Mode::S), "a reader behind a writer waits, or writers starve");
    assert!(lm.release(0, 1).is_empty(), "one reader is still in");
    assert_eq!(lm.release(1, 1), vec![2], "the writer gets it when the last reader leaves");
    assert_eq!(lm.release(2, 1), vec![3]);
    assert!(lm.release(3, 1).is_empty());
    assert!(lm.is_idle());
}

#[test]
fn releasing_a_writer_grants_the_whole_run_of_readers() {
    let mut lm = LockManager::default();
    assert!(lm.request(0, 5, Mode::X));
    for t in 1..=3 {
        assert!(!lm.request(t, 5, Mode::S));
    }
    assert!(!lm.request(4, 5, Mode::X));
    assert!(!lm.request(5, 5, Mode::S));
    assert_eq!(lm.release(0, 5), vec![1, 2, 3], "three readers, then the next writer waits");
    assert!(lm.release(1, 5).is_empty());
    assert!(lm.release(2, 5).is_empty());
    assert_eq!(lm.release(3, 5), vec![4]);
    assert_eq!(lm.release(4, 5), vec![5]);
}

#[test]
fn log_order_never_deadlocks_even_when_everything_conflicts() {
    // every transaction touches the same two hot keys
    let mut c = Calvin::new(1);
    let mut r = Rng(2);
    for id in 0..200 {
        let (a, b) = if r.below(2) == 0 { (0, 1) } else { (1, 0) };
        c.submit(0, Txn::new(id, Proc::Transfer { from: a, to: b, amount: 1 }));
    }
    c.seal_epoch();
    for parts in [1, 2, 4] {
        let mut rep = replica(parts);
        rep.catch_up(&c, 1, Admission::LogOrder, 5).unwrap();
        assert!(rep.max_queue() >= 100, "the queue on a hot key holds the whole batch");
    }
}

#[test]
fn a_different_global_order_is_serializable_but_replicas_diverge() {
    let c = cluster(21, 1, 80, 1);
    let log_state = serial_execute(&c.log, &initial()).0;
    let mut matches_log = 0;
    let mut distinct = std::collections::BTreeSet::new();
    for seed in 0..12u64 {
        let mut r = replica(3);
        r.catch_up(&c, 1, Admission::Permuted(seed), 1).unwrap();
        matches_log += (r.snapshot() == log_state) as usize;
        distinct.insert(format!("{:?}", r.snapshot()));
    }
    assert!(matches_log < 12, "a permuted order should rarely equal the log's own result");
    assert!(distinct.len() > 1, "different permutations should give different states");
}

#[test]
fn permuted_admission_equals_the_serial_run_of_that_permutation() {
    // serializability holds: the state is the serial result of the permuted order, which is what makes the failure subtle
    let c = cluster(22, 1, 60, 1);
    // rebuild the permutation the replica draws for seed 5 (same shuffle, same constant) and run it serially
    let mut order: Vec<usize> = (0..c.log.len()).collect();
    let mut rng = Rng(5 ^ 0x1234_5678_9ABC_DEF1);
    for i in (1..order.len()).rev() {
        order.swap(i, rng.below(i + 1));
    }
    let permuted: Vec<Txn> = order.iter().map(|&i| c.log[i].clone()).collect();
    let want = serial_execute(&permuted, &initial()).0;
    let mut r = replica(3);
    r.catch_up(&c, 1, Admission::Permuted(5), 1).unwrap();
    assert_eq!(r.snapshot(), want);
}

#[test]
fn per_partition_orders_can_deadlock() {
    let mut found = 0;
    for seed in 0..30u64 {
        let c = cluster(seed + 100, 1, 40, 1);
        let mut r = replica(4);
        if r.catch_up(&c, 1, Admission::PerPartitionPermuted(seed), 1).is_err() {
            found += 1;
        }
    }
    assert!(found > 0, "per-partition orders should deadlock on some batch");
    // and the same batches are fine in log order
    for seed in 0..30u64 {
        let c = cluster(seed + 100, 1, 40, 1);
        replica(4).catch_up(&c, 1, Admission::LogOrder, 1).unwrap();
    }
}

#[test]
fn single_partition_transactions_send_nothing() {
    let mut c = Calvin::new(1);
    // choose keys that land on one partition
    let keys: Vec<Key> = (0..200).filter(|&k| calvin_deterministic_transactions::replica::part_of(k, 4) == 0).take(6).collect();
    for (i, w) in keys.windows(2).enumerate() {
        c.submit(0, Txn::new(i as u64, Proc::Transfer { from: w[0], to: w[1], amount: 1 }));
    }
    c.seal_epoch();
    let mut r = Replica::new(4);
    r.load(&keys.iter().map(|&k| (k, 10)).collect());
    r.catch_up(&c, 1, Admission::LogOrder, 1).unwrap();
    assert_eq!(r.stats.messages, 0);
    assert_eq!(r.stats.multi_partition, 0);
    assert_eq!(r.stats.single_partition, 5);
}

#[test]
fn cross_partition_transactions_count_messages() {
    let p = |k| calvin_deterministic_transactions::replica::part_of(k, 4);
    let a = 0;
    let b = (1..200).find(|&k| p(k) != p(a)).unwrap();
    let mut c = Calvin::new(1);
    c.submit(0, Txn::new(0, Proc::Transfer { from: a, to: b, amount: 1 }));
    c.seal_epoch();
    let mut r = Replica::new(4);
    r.load(&[(a, 10), (b, 10)].into_iter().collect());
    r.catch_up(&c, 1, Admission::LogOrder, 1).unwrap();
    // both partitions read and both write: each sends its value to the other
    assert_eq!(r.stats.messages, 2);
    assert_eq!(r.stats.two_pc_messages, 4);
}

fn indirect(rep: &Replica, id: u64, idx: Key, delta: i64) -> Txn {
    Txn::new(id, Proc::Indirect { idx, predicted: rep.get(idx) as u64, delta })
}

#[test]
fn a_stale_prediction_restarts_and_the_resubmission_commits() {
    let mut init = BTreeMap::new();
    init.insert(100, 5); // the index key: points at key 5
    init.insert(5, 1000);
    init.insert(6, 2000);
    let mut r = Replica::new(3);
    r.load(&init);
    let mut c = Calvin::new(1);
    // reconnaissance: the client reads the index and sees 5
    let t = indirect(&r, 1, 100, 7);
    // before it runs, another transaction repoints the index at 6
    c.submit(0, Txn::new(0, Proc::Put { key: 100, val: 6 }));
    c.submit(0, t.clone());
    c.seal_epoch();
    r.catch_up(&c, 1, Admission::LogOrder, 1).unwrap();
    assert_eq!(r.outcomes, vec![Outcome::Committed, Outcome::Restart]);
    assert_eq!(r.get(5), 1000, "a restarted transaction writes nothing");
    assert_eq!(r.get(6), 2000);
    // the client redoes the reconnaissance and resubmits
    let t2 = indirect(&r, 2, 100, 7);
    c.submit(0, t2);
    c.seal_epoch();
    r.catch_up(&c, 2, Admission::LogOrder, 1).unwrap();
    assert_eq!(r.outcomes[2], Outcome::Committed);
    assert_eq!(r.get(6), 2007);
    assert_eq!(r.stats.restarted, 1);
}

#[test]
fn restarts_are_the_same_on_every_replica() {
    let mut init = BTreeMap::new();
    for k in 0..10 {
        init.insert(k, 100 + k as i64);
    }
    init.insert(50, 3);
    let probe = {
        let mut r = Replica::new(1);
        r.load(&init);
        r
    };
    let mut c = Calvin::new(2);
    c.submit(0, indirect(&probe, 0, 50, 1));
    c.submit(0, Txn::new(1, Proc::Put { key: 50, val: 4 }));
    c.submit(0, indirect(&probe, 2, 50, 1));
    c.seal_epoch();
    let (want, outs) = serial_execute(&c.log, &init);
    for parts in [1, 2, 5] {
        let mut r = Replica::new(parts);
        r.load(&init);
        r.catch_up(&c, 1, Admission::LogOrder, parts as u64).unwrap();
        assert_eq!(r.snapshot(), want);
        assert_eq!(r.outcomes, outs);
    }
    assert_eq!(outs, vec![Outcome::Committed, Outcome::Committed, Outcome::Restart]);
}
