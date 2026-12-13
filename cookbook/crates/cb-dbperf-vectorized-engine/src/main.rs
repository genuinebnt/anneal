//! `cargo run --release -p cb-dbperf-vectorized-engine` (about 60 seconds).

use dbperf_vectorized::columns::Table;
use dbperf_vectorized::exec::*;
use perf_measure::harness::{bench, Config};
use perf_measure::stats::summarize;
use std::time::Duration;

fn ns_per_row(cfg: &Config, n: usize, f: impl FnMut() -> u64) -> f64 {
    summarize(&bench(cfg, f).ns_per_iter).median / n as f64
}

fn main() {
    let cfg = Config { warmup: Duration::from_millis(100), samples: 10, target_sample: Duration::from_millis(40) };
    let n = 8 << 20;
    let t = Table::generate(n, 1);
    let want = oracle(&t, 500, 500);
    assert_eq!(volcano(&t, 500, 500), want);

    println!("== 1. Execution model, 8 M rows, first predicate keeps 50%, second 50%: ns per input row ==");
    let rows = [
        ("volcano (one row, dyn call)", ns_per_row(&cfg, n, || volcano(&t, 500, 500))),
        ("vectorized v=1024", ns_per_row(&cfg, n, || vectorized(&t, 500, 500, 1024))),
        ("bitmap v=1024", ns_per_row(&cfg, n, || bitmap(&t, 500, 500, 1024))),
        ("predicated (no selection)", ns_per_row(&cfg, n, || predicated(&t, 500, 500))),
        ("fused loop with branches", ns_per_row(&cfg, n, || fused(&t, 500, 500))),
    ];
    for (name, v) in rows {
        println!("{:<30} {:>8.2}", name, v);
    }

    println!("\n== 2. Vector size, same query: ns per input row ==");
    println!("{:>10} {:>12} {:>10} {:>14}", "v", "selection", "bitmap", "intermediates");
    for v in [16usize, 64, 128, 256, 512, 1024, 2048, 4096, 8192, 16_384, 65_536, 1 << 20, 8 << 20] {
        println!("{:>10} {:>12.2} {:>10.2} {:>11} KiB", v, ns_per_row(&cfg, n, || vectorized(&t, 500, 500, v)), ns_per_row(&cfg, n, || bitmap(&t, 500, 500, v)), 2 * v * 4 / 1024);
    }

    println!("\n== 3. Selectivity of the first predicate (second keeps 50%): ns per input row ==");
    println!("{:>10} {:>12} {:>12} {:>12} {:>12}", "first keeps", "selection", "bitmap", "predicated", "fused");
    for c1 in [10u32, 100, 300, 500, 700, 900, 990] {
        println!(
            "{:>9.0}% {:>12.2} {:>12.2} {:>12.2} {:>12.2}",
            c1 as f64 / 10.0,
            ns_per_row(&cfg, n, || vectorized(&t, c1, 500, 1024)),
            ns_per_row(&cfg, n, || bitmap(&t, c1, 500, 1024)),
            ns_per_row(&cfg, n, || predicated(&t, c1, 500)),
            ns_per_row(&cfg, n, || fused(&t, c1, 500)),
        );
    }

    println!("\n== 4. An expensive projection (16 dependent steps per row): ns per input row ==");
    println!("{:>10} {:>12} {:>12}", "keeps", "selection", "predicated");
    for c1 in [10u32, 100, 300, 600, 990] {
        println!(
            "{:>9.1}% {:>12.2} {:>12.2}",
            c1 as f64 / 20.0,
            ns_per_row(&cfg, n, || vectorized_heavy(&t, c1, 500, 16, 1024)),
            ns_per_row(&cfg, n, || predicated_heavy(&t, c1, 500, 16)),
        );
    }
}
