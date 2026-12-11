use calvin_deterministic_transactions::Rng;
use calvin_deterministic_transactions::cluster::Calvin;
use calvin_deterministic_transactions::locks::{LockManager, Mode};
use calvin_deterministic_transactions::replica::{Admission, Replica, part_of};
use calvin_deterministic_transactions::txn::{Key, Outcome, Proc, Txn, serial_execute};
use std::collections::BTreeMap;

fn accounts(n: u64, balance: i64) -> BTreeMap<Key, i64> {
    (0..n).map(|k| (k, balance)).collect()
}

fn transfers(seed: u64, n: u64, keys: u64, multi: f64, parts: usize) -> Vec<Txn> {
    // `multi` of the transfers cross partitions; the rest stay on one
    let mut r = Rng(seed);
    let mut out = Vec::new();
    for id in 0..n {
        let a = r.next_u64() % keys;
        let want_multi = (r.next_u64() % 1000) as f64 / 1000.0 < multi;
        let mut b = r.next_u64() % keys;
        while b == a || (part_of(a, parts) != part_of(b, parts)) == !want_multi {
            b = r.next_u64() % keys;
        }
        out.push(Txn::new(id, Proc::Transfer { from: a, to: b, amount: (r.next_u64() % 30) as i64 }));
    }
    out
}

fn main() {
    println!("== 1. Sequencers and the global log ==");
    let mut c = Calvin::new(3);
    let put = |id: u64| Txn::new(id, Proc::Put { key: id, val: 0 });
    for (s, id) in [(2, 10), (0, 11), (2, 12), (1, 13)] {
        c.submit(s, put(id));
    }
    c.seal_epoch();
    for (s, id) in [(1, 14), (0, 15)] {
        c.submit(s, put(id));
    }
    c.seal_epoch();
    let order: Vec<u64> = c.log.iter().map(|t| t.id).collect();
    println!("submitted: seq2:10 seq0:11 seq2:12 seq1:13 | seq1:14 seq0:15");
    println!("log:       {order:?} (epoch 0 = first 4, merged by sequencer id; epoch 1 = last 2)");
    assert_eq!(order, vec![11, 13, 10, 12, 15, 14]);

    println!("\n== 2. Deterministic locking, traced ==");
    // T0 transfers 1->2, T1 reads 1 and 3 into 4, T2 reads 3, T3 writes 3. Requests are made in this order.
    let mut lm = LockManager::default();
    let reqs: [(usize, u64, Mode, &str); 7] = [
        (0, 1, Mode::X, "T0 X(1)"),
        (0, 2, Mode::X, "T0 X(2)"),
        (1, 1, Mode::S, "T1 S(1)"),
        (1, 3, Mode::S, "T1 S(3)"),
        (1, 4, Mode::X, "T1 X(4)"),
        (2, 3, Mode::S, "T2 S(3)"),
        (3, 3, Mode::X, "T3 X(3)"),
    ];
    for (t, k, m, label) in reqs {
        let g = lm.request(t, k, m);
        println!("  request {label:<8} -> {}", if g { "granted" } else { "waits" });
    }
    println!("  T0 finishes: release(1) wakes {:?}, release(2) wakes {:?}", lm.release(0, 1), lm.release(0, 2));
    println!("  T1 finishes: release(1) {:?}, release(3) wakes {:?}, release(4) {:?}", lm.release(1, 1), lm.release(1, 3), lm.release(1, 4));
    println!("  (T2 had S(3) granted next to T1's S(3), so T3 waited behind both and wakes when the last reader leaves)");

    println!("\n== 3. Replicas agree with the serial run, whatever their shape and timing ==");
    let init = accounts(200, 100);
    let mut cal = Calvin::new(4);
    let mut r = Rng(1);
    let mut id = 0;
    for _epoch in 0..8 {
        for _ in 0..500 {
            let s = r.below(4);
            let a = r.next_u64() % 200;
            let mut b = r.next_u64() % 200;
            while b == a {
                b = r.next_u64() % 200;
            }
            let t = match r.below(4) {
                0 => Proc::Add { key: a, delta: 5 },
                1 => Proc::SumInto { srcs: vec![a, b], dst: (a + b) % 200 },
                _ => Proc::Transfer { from: a, to: b, amount: (r.next_u64() % 150) as i64 },
            };
            cal.submit(s, Txn::new(id, t));
            id += 1;
        }
        cal.seal_epoch();
    }
    let (want, outs) = serial_execute(&cal.log, &init);
    let aborts = outs.iter().filter(|o| matches!(o, Outcome::Aborted(_))).count();
    println!("{} transactions in {} epochs; serial oracle: {aborts} deterministic aborts", cal.log.len(), cal.epochs());
    println!("{:<12} {:>10} {:>10} {:>10} {:>11} {:>9}", "partitions", "committed", "aborted", "msgs", "2PC msgs", "max queue");
    for (i, parts) in [1usize, 2, 4, 8, 16].into_iter().enumerate() {
        let mut rep = Replica::new(parts);
        rep.load(&init);
        rep.catch_up(&cal, cal.epochs(), Admission::LogOrder, 100 + i as u64).unwrap();
        assert_eq!(rep.snapshot(), want);
        assert_eq!(rep.outcomes, outs);
        println!("{parts:<12} {:>10} {:>10} {:>10} {:>11} {:>9}", rep.stats.committed, rep.stats.aborted, rep.stats.messages, rep.stats.two_pc_messages, rep.max_queue());
    }
    println!("every replica reached the serial state and the same outcomes with different partition counts and random ready-order");

    println!("\n== 4. Aborts are decided identically and write nothing ==");
    let tr = transfers(9, 2000, 60, 0.5, 4);
    let mut cal2 = Calvin::new(1);
    for t in &tr {
        cal2.submit(0, t.clone());
    }
    cal2.seal_epoch();
    let init2 = accounts(60, 40);
    let mut rep = Replica::new(4);
    rep.load(&init2);
    rep.catch_up(&cal2, 1, Admission::LogOrder, 3).unwrap();
    let sum2: i64 = rep.snapshot().values().sum();
    println!("2000 transfers over 60 accounts: committed {}, aborted {}, money {} -> {sum2}", rep.stats.committed, rep.stats.aborted, 60 * 40);
    assert_eq!(sum2, 60 * 40);
    assert!(rep.stats.aborted > 0);

    println!("\n== 5. Dependent transactions: reconnaissance and restart ==");
    let mut init3 = BTreeMap::new();
    init3.insert(1000, 5u64 as i64);
    init3.insert(5, 100);
    init3.insert(6, 200);
    let mut rep = Replica::new(3);
    rep.load(&init3);
    let mut cal3 = Calvin::new(1);
    let predicted = rep.get(1000) as u64;
    let t = Txn::new(1, Proc::Indirect { idx: 1000, predicted, delta: 7 });
    cal3.submit(0, Txn::new(0, Proc::Put { key: 1000, val: 6 }));
    cal3.submit(0, t);
    cal3.seal_epoch();
    rep.catch_up(&cal3, 1, Admission::LogOrder, 1).unwrap();
    println!("client predicted target {predicted}; an earlier transaction in the same epoch repointed the index to 6");
    println!("outcomes {:?}; key 5 = {}, key 6 = {}", rep.outcomes, rep.get(5), rep.get(6));
    assert_eq!(rep.outcomes, vec![Outcome::Committed, Outcome::Restart]);
    let t2 = Txn::new(2, Proc::Indirect { idx: 1000, predicted: rep.get(1000) as u64, delta: 7 });
    cal3.submit(0, t2);
    cal3.seal_epoch();
    rep.catch_up(&cal3, 2, Admission::LogOrder, 1).unwrap();
    println!("after redoing the reconnaissance: outcomes {:?}; key 6 = {}", rep.outcomes, rep.get(6));
    assert_eq!(rep.get(6), 207);

    println!("\n== 6. The two ways to break determinism ==");
    let mut cal4 = Calvin::new(1);
    let mut r = Rng(77);
    for id in 0..300 {
        let a = r.next_u64() % 30;
        let mut b = r.next_u64() % 30;
        while b == a {
            b = r.next_u64() % 30;
        }
        cal4.submit(0, Txn::new(id, Proc::Transfer { from: a, to: b, amount: (r.next_u64() % 80) as i64 }));
    }
    cal4.seal_epoch();
    let init4 = accounts(30, 50);
    let want4 = serial_execute(&cal4.log, &init4).0;
    let mut diverged = 0;
    let mut deadlocked = 0;
    let trials = 20;
    for seed in 0..trials {
        let mut a = Replica::new(4);
        a.load(&init4);
        a.catch_up(&cal4, 1, Admission::Permuted(seed), 1).unwrap();
        diverged += (a.snapshot() != want4) as u64;
        let mut b = Replica::new(4);
        b.load(&init4);
        deadlocked += b.catch_up(&cal4, 1, Admission::PerPartitionPermuted(seed), 1).is_err() as u64;
    }
    println!("same batch of 300 transfers, {trials} replicas each:");
    println!("  global order differs from the log: {diverged}/{trials} replicas end in a state other than the log's serial state (all still serializable)");
    println!("  each partition has its own order:  {deadlocked}/{trials} replicas deadlock");
    let mut ok = Replica::new(4);
    ok.load(&init4);
    ok.catch_up(&cal4, 1, Admission::LogOrder, 1).unwrap();
    assert_eq!(ok.snapshot(), want4);
    assert!(diverged > 0 && deadlocked > 0);

    println!("\n== 7. What the commit protocol would have cost ==");
    println!("{:<14} {:>12} {:>12} {:>12}", "multi-part %", "Calvin msgs", "2PC msgs", "txns");
    for multi in [0.0, 0.1, 0.5, 1.0] {
        let log = transfers(5, 4000, 400, multi, 8);
        let mut c = Calvin::new(1);
        for t in &log {
            c.submit(0, t.clone());
        }
        c.seal_epoch();
        let mut rep = Replica::new(8);
        rep.load(&accounts(400, 1000));
        rep.catch_up(&c, 1, Admission::LogOrder, 1).unwrap();
        println!("{:<14} {:>12} {:>12} {:>12}", format!("{:.0}%", multi * 100.0), rep.stats.messages, rep.stats.two_pc_messages, rep.stats.txns);
    }
    println!("(Calvin sends read values once, in parallel, and holds locks only while it runs; 2PC's four message rounds also hold locks across two forced log writes)");

    println!("\n== 8. Recovery is replay ==");
    let mut fresh = Replica::new(6);
    fresh.load(&init);
    fresh.catch_up(&cal, cal.epochs(), Admission::LogOrder, 42).unwrap();
    assert_eq!(fresh.snapshot(), want);
    println!("a replica built from scratch replayed {} epochs ({} transactions) and matches the others", cal.epochs(), cal.log.len());

    println!("\nall assertions passed");
}
