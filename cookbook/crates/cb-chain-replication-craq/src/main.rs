use chain_replication_craq::Rng;
use chain_replication_craq::check::check_linearizable;
use chain_replication_craq::cluster::{Cluster, Mode};

fn show(c: &Cluster, key: u64, label: &str) {
    let v: Vec<String> = c.view(key).iter().map(|(n, v, clean)| format!("n{n}={}{}", v.map_or("-".into(), |x| x.to_string()), if *clean { "" } else { "*" })).collect();
    println!("  {label:<44} {}", v.join("  "));
}

fn main() {
    println!("== 1. One write, step by step (* = dirty: held but not known committed) ==");
    let mut c = Cluster::new(4, Mode::Craq, 1);
    c.write(7, 100);
    show(&c, 7, "invoked");
    for (i, what) in ["client -> head", "head -> n1", "n1 -> n2", "n2 -> tail: tail commits, ack starts back", "ack reaches n2", "ack reaches n1", "ack reaches head"].iter().enumerate() {
        c.step();
        show(&c, 7, what);
        if i == 3 {
            assert!(c.history[0].resp.is_some());
        }
    }
    println!("  the client was answered at the tail's commit; the dirty marks cleared one hop at a time on the way back");

    println!("\n== 2. A read at a dirty node ==");
    let mut c = Cluster::new(4, Mode::Craq, 1);
    c.write(1, 10);
    c.run_until_idle();
    c.write(1, 20);
    c.step();
    c.step();
    c.step();
    show(&c, 1, "write 20 has reached n0, n1, n2");
    let op = c.read(1, 1);
    c.deliver(None, 1); // client -> n1: n1 is dirty, so it asks the tail
    c.deliver(Some(1), 3); // the query reaches the tail, which has not seen write 20
    c.deliver(Some(3), 1); // the reply names version 1 (value 10)
    println!("  read at n1 (dirty) asked the tail ({} version query) and returned {:?}", c.stats.version_queries, c.history[op].result.unwrap());
    assert_eq!(c.history[op].result, Some(Some(10)));
    c.run_until_idle();
    let op2 = c.read(1, 1);
    c.run_until_idle();
    println!("  after the write commits, the same read returns {:?} with no query ({} total)", c.history[op2].result.unwrap(), c.stats.version_queries);
    assert_eq!(c.history[op2].result, Some(Some(20)));

    println!("\n== 3. Read load: who serves it ==");
    println!("{:<8} {:<10} {:>8} {:>26} {:>12}", "mode", "writes", "queries", "reads served per node", "busiest");
    for mode in [Mode::Classic, Mode::Craq] {
        for write_pct in [1u64, 10, 50] {
            let mut c = Cluster::new(5, mode, 3);
            let mut rng = Rng(write_pct);
            let mut val = 1;
            for round in 0..4000u64 {
                for _ in 0..3 {
                    c.step();
                }
                if rng.next_u64() % 100 < write_pct {
                    c.write(rng.next_u64() % 20, val);
                    val += 1;
                } else {
                    c.read(rng.next_u64() % 20, (round % 5) as usize);
                }
            }
            c.run_until_idle();
            let total: u64 = c.stats.reads_served.iter().sum();
            let busiest = *c.stats.reads_served.iter().max().unwrap();
            println!("{:<8} {:<10} {:>8} {:>26} {:>11.0}%", format!("{mode:?}"), format!("{write_pct}%"), c.stats.version_queries, format!("{:?}", c.stats.reads_served), 100.0 * busiest as f64 / total as f64);
        }
    }
    println!("  classic puts every read on the tail; CRAQ spreads them, and the share that needs the tail grows with the write rate");

    println!("\n== 4. Failures: head, middle, tail ==");
    for (name, victim_pos) in [("head", 0usize), ("middle", 2), ("tail", 4)] {
        let mut c = Cluster::new(5, Mode::Craq, 11);
        let mut rng = Rng(5);
        for i in 0..40u64 {
            c.write(rng.next_u64() % 3, i + 1);
            c.read(rng.next_u64() % 3, rng.below(5));
            for _ in 0..rng.below(4) {
                c.step();
            }
            if i == 20 {
                let f = c.chain[victim_pos];
                c.fail(f);
            }
        }
        c.run_until_idle();
        let done = c.history.iter().filter(|o| o.resp.is_some()).count();
        let ok = check_linearizable(&c.history).is_ok();
        let clean = (0..3).all(|k| c.view(k).iter().all(|x| x.2 && x.1 == c.view(k)[0].1));
        println!("  lose the {name:<6} chain {:?}: {done}/{} operations completed, linearizable {ok}, replicas identical {clean}", c.chain, c.history.len());
        assert!(ok && clean);
    }
    println!("  operations that never complete are writes or reads that were in flight to the dead node; clients retry them");

    println!("\n== 5. Random search with a checker ==");
    for (mode, faults) in [(Mode::Classic, true), (Mode::Craq, true), (Mode::DirtyLocal, false)] {
        let mut bad = 0;
        let mut first = None;
        let n = 150;
        for seed in 1..=n {
            let mut rng = Rng(seed);
            let mut c = Cluster::new(4, mode, seed * 31 + 7);
            let mut val = 1;
            let mut ops = 0;
            while ops < 30 {
                match rng.below(10) {
                    0..=2 => {
                        c.write(rng.next_u64() % 2, val);
                        val += 1;
                        ops += 1;
                    }
                    3..=6 => {
                        c.read(rng.next_u64() % 2, rng.below(8));
                        ops += 1;
                    }
                    7 if faults && c.chain.len() > 1 && rng.below(6) == 0 => {
                        let f = c.chain[rng.below(c.chain.len())];
                        c.fail(f);
                    }
                    _ => {
                        for _ in 0..1 + rng.below(4) {
                            c.step();
                        }
                    }
                }
            }
            c.run_until_idle();
            if check_linearizable(&c.history).is_err() {
                bad += 1;
                first.get_or_insert(seed);
            }
        }
        println!("  {:<11} {n} random schedules{}: {bad} not linearizable{}", format!("{mode:?}"), if faults { " with failures" } else { "" }, first.map_or(String::new(), |s| format!(" (first: seed {s})")));
        if mode == Mode::DirtyLocal {
            assert!(bad > 0);
        } else {
            assert_eq!(bad, 0);
        }
    }

    println!("\nall assertions passed");
}
