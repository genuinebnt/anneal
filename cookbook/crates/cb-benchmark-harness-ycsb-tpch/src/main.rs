use benchmark_harness_ycsb_tpch::sim::*;
use benchmark_harness_ycsb_tpch::tpch::*;
use benchmark_harness_ycsb_tpch::ycsb::*;
use std::time::Instant;

fn ms(ns: u64) -> String {
    if ns >= 1_000_000 { format!("{:.1} ms", ns as f64 / 1e6) } else { format!("{:.1} us", ns as f64 / 1e3) }
}

fn main() {
    println!("== 1. What the zipfian skew does ==");
    let z = Zipf::new(1_000_000, 0.99);
    let top = |frac: f64| (0..(1_000_000.0 * frac) as u64).map(|i| z.probability(i)).sum::<f64>();
    println!("1,000,000 keys, theta 0.99: the hottest key gets {:.1}% of operations, the hottest 1% of keys get {:.0}%, the hottest 20% get {:.0}%", 100.0 * z.probability(0), 100.0 * top(0.01), 100.0 * top(0.20));

    let (n, parts) = (1_000_000u64, 8u64);
    println!("\nshare of operations landing on each of {parts} equal key ranges (400,000 reads):");
    println!("{:<12} {}", "", (0..parts).map(|i| format!("{:>6}", format!("p{i}"))).collect::<String>());
    for (name, dist) in [("zipfian", Dist::Zipfian), ("scrambled", Dist::Scrambled), ("uniform", Dist::Uniform)] {
        let mut wl = Workload::new(Mix { read: 1.0, update: 0.0, insert: 0.0, scan: 0.0, rmw: 0.0, dist }, n, 2);
        let mut c = vec![0u64; parts as usize];
        for _ in 0..400_000 {
            if let Op::Read(k) = wl.next_op() {
                c[(k * parts / n) as usize] += 1;
            }
        }
        println!("{:<12} {}", name, c.iter().map(|&x| format!("{:>5.1}%", 100.0 * x as f64 / 400_000.0)).collect::<String>());
    }

    let (n, cap, draws) = (100_000u64, 1000usize, 400_000);
    println!("\nhit rate of an LRU cache holding {}% of the keys ({draws} reads):", cap * 100 / n as usize);
    for (name, dist) in [("uniform", Dist::Uniform), ("zipfian", Dist::Zipfian), ("scrambled", Dist::Scrambled), ("hotspot 80/20", Dist::Hotspot)] {
        let mut wl = Workload::new(Mix { read: 1.0, update: 0.0, insert: 0.0, scan: 0.0, rmw: 0.0, dist }, n, 1);
        let h = lru_hit_rate(cap, (0..draws).map(move |_| if let Op::Read(k) = wl.next_op() { k } else { 0 }));
        println!("  {name:<14} {:>5.1}%", 100.0 * h);
    }

    println!("\n== 2. YCSB workloads A to F on two toy stores (1,000,000 records, 1,000,000 operations, every read verified) ==");
    println!("{:<4} {:<9} {:>10} {:>10} {:>10} {:>10} {:>9} {:>6}", "wl", "store", "ops/s", "read p50", "read p99", "write p99", "verified", "wrong");
    let records = 1_000_000u64;
    for name in ['A', 'B', 'C', 'D', 'E', 'F'] {
        // Every run starts from the freshly loaded state: the runner checks each read against its own model of the data, so a
        // store that still holds the previous workload's updates would (rightly) be reported wrong.
        let (mut bs, mut hsr) = (BTreeStore::default(), HashStore::default());
        load(&mut bs, records);
        load(&mut hsr, records);
        for (sname, rep) in [
            ("btree", run(&mut bs, &mut Workload::new(core_workload(name), records, 7), records, 1_000_000)),
            ("hash", run(&mut hsr, &mut Workload::new(core_workload(name), records, 7), records, 1_000_000)),
        ] {
            let q = |h: &perf_measure::histogram::Histogram, p: f64| if h.is_empty() { "-".to_string() } else { ms(h.quantile(p)) };
            let note = if rep.unsupported > 0 { format!("  ({} scans unsupported)", rep.unsupported) } else { String::new() };
            let ops = if rep.unsupported > 0 { "n/a".to_string() } else { format!("{:.0}", rep.throughput()) };
            println!("{:<4} {:<9} {:>10} {:>10} {:>10} {:>10} {:>9} {:>6}{note}", name, sname, ops, q(&rep.read, 0.5), q(&rep.read, 0.99), q(&rep.write, 0.99), rep.verified, rep.wrong);
            assert_eq!(rep.wrong, 0);
        }
    }

    println!("\n== 3. A one-second stall, seen by a closed loop and by an open loop ==");
    let service = |i: usize| if i == 5000 { 1_000_000_000u64 } else { 100_000 };
    let (cl, op) = (closed_loop(10_000, service), open_loop(10_000, 1_000_000, service));
    println!("10,000 requests meant to be 1 ms apart; each takes 0.1 ms except request 5,000, which takes 1 s");
    println!("{:<12} {:>10} {:>10} {:>10} {:>10}", "", "p50", "p99", "p99.9", "max");
    for (name, h) in [("closed loop", &cl), ("open loop", &op)] {
        println!("{:<12} {:>10} {:>10} {:>10} {:>10}", name, ms(h.quantile(0.5)), ms(h.quantile(0.99)), ms(h.quantile(0.999)), ms(h.max()));
    }
    assert!(op.quantile(0.99) > 100 * cl.quantile(0.99));

    println!("\n== 4. A TPC-H-like workload, scale factor 0.1 ==");
    let t0 = Instant::now();
    let t = generate(0.1, 1);
    println!("generated {} customers, {} orders, {} line items in {:.2?}", t.customer.segment.len(), t.orders.custkey.len(), t.lineitem.orderkey.len(), t0.elapsed());
    let best = |f: &dyn Fn()| (0..7).map(|_| { let s = Instant::now(); f(); s.elapsed().as_secs_f64() }).fold(f64::MAX, f64::min);
    let (r1, r3, r6) = (q1(&t), q3(&t), q6(&t));
    let times = [("Q1", best(&|| { std::hint::black_box(q1(&t)); })), ("Q3", best(&|| { std::hint::black_box(q3(&t)); })), ("Q6", best(&|| { std::hint::black_box(q6(&t)); }))];
    for (q, s) in times {
        println!("  {q}: best of 7 runs {:>8.2} ms", s * 1e3);
    }
    let geo = (times.iter().map(|(_, s)| s.ln()).sum::<f64>() / 3.0).exp();
    println!("  geometric mean {:.2} ms (TPC-H's power metric uses a geometric mean so no one query dominates)", geo * 1e3);
    println!("\nQ1 pricing summary:");
    println!("  {:<4} {:<4} {:>10} {:>16} {:>16} {:>9} {:>9} {:>9} {:>8}", "flag", "stat", "sum_qty", "sum_base_price", "sum_disc_price", "avg_qty", "avg_price", "avg_disc", "count");
    for r in &r1 {
        println!("  {:<4} {:<4} {:>10} {:>16.2} {:>16.2} {:>9.2} {:>9.2} {:>9.4} {:>8}", r.returnflag as char, r.linestatus as char, r.sum_qty, r.sum_base_price as f64 / 100.0, r.sum_disc_price as f64 / 1e4, r.avg_qty(), r.avg_price_dollars(), r.avg_disc(), r.count);
    }
    println!("\nQ3 top 3 of 10: order, revenue, orderdate (days from 1992-01-01)");
    for r in r3.iter().take(3) {
        println!("  {:>8} {:>14.2} {:>6}", r.orderkey, r.revenue as f64 / 1e4, r.orderdate);
    }
    println!("\nQ6 revenue change: {:.2}", r6 as f64 / 1e4);
    println!("\nall assertions passed");
}
