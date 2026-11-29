//! The demo: runs the scripted scenarios and the differential fuzz (the same checks `cargo test` runs), then measures
//! pauses and throughput of every collector.   Run: cargo run --release -p cb-garbage-collectors

use garbage_collectors::checks::{
    FUZZ_OPS, FUZZ_SEEDS, barrier_off_runs, demo_cheney, demo_generational, demo_incremental,
    demo_mark_sweep, demo_refcount, drive, fuzz_collector,
};
use garbage_collectors::collectors;

/// Count, median, max and mean of the pause sizes (objects scanned or swept per GC step).
fn pause_stats(p: &[usize]) -> (usize, usize, usize, f64) {
    if p.is_empty() {
        return (0, 0, 0, 0.0);
    }
    let mut s = p.to_vec();
    s.sort_unstable();
    (
        p.len(),
        s[s.len() / 2],
        *s.last().unwrap(),
        p.iter().sum::<usize>() as f64 / p.len() as f64,
    )
}

fn main() {
    for line in [
        demo_mark_sweep(),
        demo_incremental(),
        demo_cheney(),
        demo_generational(),
        demo_refcount(),
    ] {
        println!("{line}");
    }

    println!(
        "\n== differential fuzz: random mutator vs reachability oracle ({} seeds x {}k ops) ==",
        FUZZ_SEEDS.len(),
        FUZZ_OPS / 1000
    );
    for h in collectors().iter().map(|h| h.name()) {
        let (cycles, checks) = fuzz_collector(h);
        println!("  {h:<26} OK  gc cycles {cycles:>4}, oracle checks {checks:>4}");
    }

    println!("\n== barrier OFF under the random mutator (expected to be caught by the oracle) ==");
    for generational in [true, false] {
        let (name, caught) = barrier_off_runs(generational);
        println!("  {name:<26} oracle caught corruption in {caught}/8 random runs");
    }

    println!(
        "\n== pauses (objects scanned/swept per GC step) and throughput, 300k ops, 32 roots =="
    );
    println!(
        "  {:<26} {:>6} {:>7} {:>8} {:>8} {:>9} {:>8} {:>10}",
        "collector", "pauses", "median", "max", "mean", "gc ms", "total ms", "Mops/s"
    );
    for mut heap in collectors() {
        let name = heap.name();
        let rep = drive(heap.as_mut(), 7, 300_000, 32, false).expect("unverified run");
        let (n, med, max, mean) = pause_stats(heap.pauses());
        println!(
            "  {name:<26} {n:>6} {med:>7} {max:>8} {mean:>8.1} {:>9.1} {:>8.1} {:>10.2}   (peak live {})",
            rep.gc_time.as_secs_f64() * 1e3,
            rep.total.as_secs_f64() * 1e3,
            300_000.0 / rep.total.as_secs_f64() / 1e6,
            rep.max_live
        );
    }
    println!("(timings are machine-dependent and never asserted; pauses are in objects touched)");
}
