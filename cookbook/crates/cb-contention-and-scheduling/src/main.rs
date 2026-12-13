//! Every table of the lab. `cargo run --release -p cb-contention-and-scheduling` (about 1 minute).

use contention_lab::exec::{starve, Hog};
use contention_lab::pool::*;
use contention_lab::queueing::*;
use contention_lab::tls::{access_costs, run_counter, Kind};
use perf_measure::histogram::Histogram;
use std::time::Duration;

fn heading(s: &str) {
    println!("\n== {s} ==");
}

fn ms(ns: f64) -> f64 {
    ns / 1e6
}

fn light(s: &Stats) -> (u64, u64) {
    let mut h = Histogram::new();
    for c in 1..s.latencies.len() {
        h.merge(&s.latencies[c]);
    }
    (h.quantile(0.5), h.quantile(0.99))
}

fn main() {
    heading("1. Thread-local access, one thread (ns per access)");
    for (name, ns) in access_costs() {
        println!("{name:<44} {ns:>6.2}");
    }

    heading("2. A hot counter, 2,000,000 increments per thread (wall ns per increment per thread)");
    println!("{:>7} {:>14} {:>14} {:>16}", "threads", "Mutex<u64>", "AtomicU64", "thread-local batch");
    for t in [1, 2, 4] {
        let ops = 2_000_000;
        let (m, a, b) = (run_counter(Kind::SharedMutex, t, ops), run_counter(Kind::SharedAtomic, t, ops), run_counter(Kind::Batched, t, ops));
        assert!(m.1 == a.1 && a.1 == b.1 && b.1 == t as u64 * ops);
        println!("{t:>7} {:>14.1} {:>14.1} {:>16.2}", m.0, a.0, b.0);
    }

    heading("3. Pools: 40 ms of work in tasks of one size (wall ms, and speed-up over one worker)");
    let npu = ns_per_unit();
    println!("one unit of work: {npu:.2} ns");
    let total_units = (40e6 / npu) as u64;
    for (grain_ns, sizes, label) in [(100.0, Sizes::Uniform, "100 ns tasks"), (2_000.0, Sizes::Uniform, "2 us tasks"), (50_000.0, Sizes::Uniform, "50 us tasks"), (2_000.0, Sizes::HeavyTail, "2 us mean, heavy tail")] {
        let n = (40e6 / grain_ns) as usize;
        let tasks = make_tasks(n, total_units, sizes);
        let base = (0..3).map(|_| run_shared(1, &tasks).wall_ns).fold(f64::MAX, f64::min);
        println!("-- {label}: {n} tasks, one worker {:.1} ms", ms(base));
        println!("{:>8} {:>16} {:>18} {:>18} {:>10}", "workers", "shared queue", "stealing, dealt", "stealing, skewed", "stolen");
        for w in [2, 4] {
            let best = |f: &dyn Fn() -> Outcome| (0..3).map(|_| f()).min_by(|a, b| a.wall_ns.partial_cmp(&b.wall_ns).unwrap()).unwrap();
            let (s, d, k) = (best(&|| run_shared(w, &tasks)), best(&|| run_stealing(w, &tasks, Start::Balanced)), best(&|| run_stealing(w, &tasks, Start::Skewed)));
            println!("{w:>8} {:>9.1} ({:>3.1}x) {:>11.1} ({:>3.1}x) {:>11.1} ({:>3.1}x) {:>10}", ms(s.wall_ns), base / s.wall_ns, ms(d.wall_ns), base / d.wall_ns, ms(k.wall_ns), base / k.wall_ns, k.stolen);
        }
    }

    heading("4. A blocked executor: gap between polls of a task that only yields (microseconds)");
    println!("{:<46} {:>8} {:>9} {:>9} {:>9} {:>9}", "setup (5 ms of work per hog turn, 400 ms run)", "ticks", "p50", "p99", "max", "hog turns");
    let slice = Duration::from_millis(5);
    let run_for = Duration::from_millis(400);
    for (workers, hogs, hog, label) in [
        (1, 0, Hog::None, "1 worker, no hog"),
        (1, 1, Hog::Blocking, "1 worker, 1 hog that blocks (sleep)"),
        (1, 1, Hog::CpuNoYield, "1 worker, 1 hog that computes without yielding"),
        (1, 1, Hog::CpuBudget, "1 worker, 1 hog that yields every 50 us"),
        (1, 1, Hog::OffThread, "1 worker, 1 hog that blocks on its own thread"),
        (2, 1, Hog::Blocking, "2 workers, 1 blocking hog"),
        (2, 2, Hog::Blocking, "2 workers, 2 blocking hogs"),
    ] {
        let r = starve(workers, hogs, hog, slice, run_for);
        println!("{label:<46} {:>8} {:>9.1} {:>9.1} {:>9.1} {:>9}", r.ticks, r.p50_us, r.p99_us, r.max_us, r.hog_work_done);
    }

    heading("5. Head-of-line blocking (simulation, exact). One 5 ms job per 25 ms; seven connections with a 40 us job per ms");
    let mut jobs = mixed_arrivals(1, 5000, 40, 25_000, 400, 5);
    jobs.extend(mixed_arrivals(8, 5000, 40, 1000, 10_000, 9).into_iter().filter(|j| j.class != 0));
    jobs.sort_by_key(|j| (j.arrive, j.class));
    let total: u64 = jobs.iter().map(|j| j.service).sum();
    let horizon = jobs.last().unwrap().arrive;
    println!("{} jobs, one server would be {:.0}% busy", jobs.len(), 100.0 * total as f64 / horizon as f64);
    println!("{:<44} {:>12} {:>12}", "light jobs' latency in microseconds", "p50", "p99");
    let rows: Vec<(&str, Stats)> = vec![
        ("one server, one FIFO queue", simulate(&jobs, 1, Discipline::Fifo, Overflow::Unbounded, 8)),
        ("one server, a queue per connection", simulate(&jobs, 1, Discipline::PerClass, Overflow::Unbounded, 8)),
        ("two servers, one FIFO queue", simulate(&jobs, 2, Discipline::Fifo, Overflow::Unbounded, 8)),
        ("bulkhead: the light jobs alone on a server", simulate(&jobs.iter().copied().filter(|j| j.class != 0).collect::<Vec<_>>(), 1, Discipline::Fifo, Overflow::Unbounded, 8)),
        ("one server, time slices of 100 us, free switch", simulate_time_sliced(&jobs, 100, 0, 8)),
        ("one server, time slices of 100 us, 20 us switch", simulate_time_sliced(&jobs, 100, 20, 8)),
        ("one server, time slices of 20 us, 20 us switch", simulate_time_sliced(&jobs, 20, 20, 8)),
    ];
    for (name, s) in &rows {
        let (p50, p99) = light(s);
        println!("{name:<44} {p50:>12} {p99:>12}");
    }
    println!("heavy job p50 / p99: FIFO {} / {}, time-sliced (free) {} / {}", rows[0].1.latencies[0].quantile(0.5), rows[0].1.latencies[0].quantile(0.99), rows[4].1.latencies[0].quantile(0.5), rows[4].1.latencies[0].quantile(0.99));

    heading("6. Backpressure (simulation, exact): 5,000 jobs, one per 100 us, each 125 us (125% load)");
    let over: Vec<Job> = (0..5000).map(|i| Job { arrive: i * 100, service: 125, class: 0 }).collect();
    println!("{:<22} {:>8} {:>8} {:>10} {:>12} {:>12} {:>16}", "policy", "served", "dropped", "max queue", "p50 latency", "p99 latency", "producer waited");
    for (name, o) in [("unbounded", Overflow::Unbounded), ("drop newest, cap 50", Overflow::DropNewest(50)), ("drop oldest, cap 50", Overflow::DropOldest(50)), ("block producer, cap 50", Overflow::Block(50))] {
        let s = simulate(&over, 1, Discipline::Fifo, o, 1);
        println!("{name:<22} {:>8} {:>8} {:>10} {:>12} {:>12} {:>13} ms", s.served, s.dropped, s.max_queue, s.latencies[0].quantile(0.5), s.latencies[0].quantile(0.99), s.producer_wait / 1000);
    }
    println!("real sync_channel(8), slow consumer, 2,000 items: most items in flight = {}", real_bounded_peak(8, 2000));
}
