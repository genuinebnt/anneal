//! `cargo run --release -p cb-dbperf-numa-placement` (about 1 minute). The VM has one NUMA node: part 1 reads the topology, part 2 is a model,
//! parts 3 and 4 are real measurements of what is left on one node.

use dbperf_numa::delegate::*;
use dbperf_numa::sim::*;
use dbperf_numa::topology;
use std::time::Instant;

fn main() {
    let t = topology::read();
    println!("== 1. Topology ({}) ==", if t.from_sysfs { "from /sys/devices/system/node" } else { "assumed: sysfs not readable" });
    for (i, c) in t.nodes.iter().enumerate() {
        println!("node {i}: {} cpus {:?}", c.len(), c);
    }
    if t.nodes.len() == 1 {
        println!("one node: every row below that needs a second node is a MODEL, and first touch cannot be seen\n");
    }

    println!("== 2. Model: 4000 morsels, 4 workers per node, node memory serves 4 readers at full speed ==");
    println!("(makespan in morsel-times; ideal = morsels / workers; a lower remote fraction and a makespan near ideal are better)");
    println!("{:>7} {:>8} {:>22} {:>11} {:>9} {:>8} {:>8}", "nodes", "remote", "placement", "policy", "makespan", "vs ideal", "remote %");
    for (nodes, remote) in [(2usize, 1.6f64), (4, 2.0)] {
        let m = Machine { nodes, workers_per_node: 4, remote, bw: 4.0 };
        let ideal = 4000.0 / (nodes * 4) as f64;
        for p in [Placement::FirstTouchOneNode, Placement::Interleaved, Placement::Partitioned] {
            for pol in [Policy::Naive, Policy::LocalFirst] {
                let o = run(m, &place(4000, nodes, p), pol);
                println!("{:>7} {:>8.1} {:>22} {:>11} {:>9.0} {:>7.2}x {:>7.0}%", nodes, remote, format!("{p:?}"), format!("{pol:?}"), o.makespan, o.makespan / ideal, o.remote_fraction * 100.0);
            }
        }
    }

    println!("\n== 3. Real: update 1 M counters (one cache line each), 4 M ops per thread: Mops/s total ==");
    println!("{:>8} {:>14} {:>9} {:>11} {:>10}", "threads", "keys", "shared", "delegated", "owned");
    let keys = 1 << 20;
    for hot in [false, true] {
        for threads in [1usize, 2, 4] {
            let per = 4_000_000;
            let ops = make_ops(keys, threads, per, hot, false, 1);
            let own = make_ops(keys, threads, per, hot, true, 1);
            let total = (threads * per) as f64;
            let time = |f: &dyn Fn() -> Vec<u64>| {
                let t0 = Instant::now();
                std::hint::black_box(f());
                total / t0.elapsed().as_secs_f64() / 1e6
            };
            let a = time(&|| shared(keys, threads, &ops));
            let b = time(&|| delegated(keys, threads, &ops, 256));
            let c = time(&|| owned(keys, threads, &own));
            println!("{:>8} {:>14} {:>9.1} {:>11.1} {:>10.1}", threads, if hot { "hot 80/1%" } else { "uniform" }, a, b, c);
        }
    }

    println!("\n== 4. First touch: fill 1 GiB, then 4 threads scan their quarter: seconds ==");
    let n = 1usize << 27; // u64 words
    for (name, parallel_fill) in [("filled by one thread", false), ("filled by the 4 scanners", true)] {
        let mut v = vec![0u64; n];
        let q = n / 4;
        let t0 = Instant::now();
        if parallel_fill {
            std::thread::scope(|s| {
                for (i, ch) in v.chunks_mut(q).enumerate() {
                    s.spawn(move || ch.iter_mut().enumerate().for_each(|(j, x)| *x = (i * q + j) as u64));
                }
            });
        } else {
            v.iter_mut().enumerate().for_each(|(j, x)| *x = j as u64);
        }
        let fill = t0.elapsed().as_secs_f64();
        let t1 = Instant::now();
        let sum: u64 = std::thread::scope(|s| {
            let hs: Vec<_> = v.chunks(q).map(|ch| s.spawn(move || ch.iter().fold(0u64, |a, &x| a.wrapping_add(x)))).collect();
            hs.into_iter().map(|h| h.join().unwrap()).fold(0u64, |a, x| a.wrapping_add(x))
        });
        std::hint::black_box(sum);
        println!("{:>28}: fill {:.3} s, scan {:.3} s", name, fill, t1.elapsed().as_secs_f64());
    }
}
