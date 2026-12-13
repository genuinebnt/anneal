//! `cargo run --release -p cb-dbperf-ingest-kernels` (about 1 minute).

use dbperf_ingest::columns::*;
use dbperf_ingest::index;
use dbperf_ingest::json;
use dbperf_ingest::number::*;
use perf_measure::harness::{bench, Config};
use perf_measure::rng::Rng;
use perf_measure::stats::summarize;
use std::hint::black_box;
use std::time::Duration;

fn csv(rows: usize, quoted_pct: u64, seed: u64) -> Vec<u8> {
    let mut r = Rng(seed);
    let mut out = Vec::with_capacity(rows * 60);
    for i in 0..rows {
        let q = r.below(100000) as i64 - 50000;
        let price = r.below(1_000_000);
        out.extend_from_slice(format!("{i},{q},{price},").as_bytes());
        let name = format!("customer-{}", r.below(100000));
        let comment = if r.below(100) < quoted_pct { format!("\"said \"\"ok\"\", then left, twice\\n{}\"", r.below(1000)) } else { format!("note{}", r.below(1000)) };
        out.extend_from_slice(name.as_bytes());
        out.push(b',');
        out.extend_from_slice(comment.as_bytes());
        out.push(b'\n');
    }
    out
}

/// About `bytes` of JSON lines; `escaped_pct` of the comments hold escaped quotes and a backslash.
fn json_lines(bytes: usize, escaped_pct: u64, seed: u64) -> Vec<u8> {
    let mut r = Rng(seed);
    let mut out = Vec::with_capacity(bytes + 200);
    let mut i = 0;
    while out.len() < bytes {
        let comment = if r.below(100) < escaped_pct { format!("said \\\"ok\\\", then C:\\\\tmp {{{}}}", r.below(1000)) } else { format!("note {}", r.below(1000)) };
        out.extend_from_slice(format!("{{\"id\":{i},\"q\":{},\"tags\":[{},{}],\"name\":\"customer-{}\",\"comment\":\"{comment}\"}}\n", r.below(100_000), r.below(10), r.below(10), r.below(100_000)).as_bytes());
        i += 1;
    }
    out
}

fn gbps(cfg: &Config, bytes: usize, f: impl FnMut() -> usize) -> f64 {
    bytes as f64 / summarize(&bench(cfg, f).ns_per_iter).median
}

fn main() {
    let cfg = Config { warmup: Duration::from_millis(100), samples: 8, target_sample: Duration::from_millis(150) };
    #[cfg(target_arch = "x86_64")]
    println!("CPU features: avx2 {}, avx512bw {}\n", is_x86_feature_detected!("avx2"), is_x86_feature_detected!("avx512bw"));
    #[cfg(target_arch = "aarch64")]
    println!("CPU features: neon {}\n", std::arch::is_aarch64_feature_detected!("neon"));

    println!("== 1. Structural index, GB/s, 8 MiB of CSV (fits in L2/L3 so memory does not cap it) ==");
    println!("{:>14} {:>8} {:>10} {:>8} {:>9} {:>8} {:>10} {:>11}", "quoted fields", "scalar", "portable", "avx2", "avx512", "neon", "neon fold", "positions/KiB");
    for pct in [0u64, 10, 50, 100] {
        let buf = csv(110_000, pct, 1);
        let n = buf.len();
        let want = index::scalar(&buf);
        assert_eq!(index::portable(&buf), want);
        assert_eq!(index::best(&buf), want);
        // An instruction set the CPU does not have prints `-`, not the speed of doing nothing.
        let simd = |f: &dyn Fn(&[u8]) -> Option<Vec<u32>>| match f(&buf) {
            Some(v) => {
                assert_eq!(v, want);
                format!("{:.2}", gbps(&cfg, n, || f(black_box(&buf)).map_or(0, |v| v.len())))
            }
            None => "-".to_string(),
        };
        println!(
            "{:>13}% {:>8.2} {:>10.2} {:>8} {:>9} {:>8} {:>10} {:>11.1}",
            pct,
            gbps(&cfg, n, || index::scalar(black_box(&buf)).len()),
            gbps(&cfg, n, || index::portable(black_box(&buf)).len()),
            simd(&index::avx2),
            simd(&index::avx512),
            simd(&index::neon),
            simd(&index::neon_fold),
            want.len() as f64 / (n as f64 / 1024.0)
        );
    }

    println!("\n== 1b. Structural index of JSON lines, GB/s, 8 MiB ==");
    println!("{:>14} {:>8} {:>10} {:>8} {:>13}", "escapes", "scalar", "portable", "neon", "positions/KiB");
    for pct in [0u64, 10, 50] {
        let buf = json_lines(8 << 20, pct, 3);
        let n = buf.len();
        let want = json::scalar(&buf);
        assert_eq!(json::portable(&buf), want);
        assert_eq!(json::neon(&buf).unwrap_or_else(|| want.clone()), want);
        println!(
            "{:>13}% {:>8.2} {:>10.2} {:>8.2} {:>13.1}",
            pct,
            gbps(&cfg, n, || json::scalar(black_box(&buf)).len()),
            gbps(&cfg, n, || json::portable(black_box(&buf)).len()),
            gbps(&cfg, n, || json::neon(black_box(&buf)).map_or(0, |v| v.len())),
            want.len() as f64 / (n as f64 / 1024.0)
        );
    }

    println!("\n== 2. Parsing integers: ns per number, 1 M numbers ==");
    println!("{:>8} {:>10} {:>10} {:>10}", "digits", "std parse", "scalar", "SWAR");
    for digits in [2usize, 8, 12, 18] {
        let mut r = Rng(digits as u64);
        let nums: Vec<String> = (0..1_000_000).map(|_| (0..digits).map(|i| (b'0' + if i == 0 { 1 + r.below(9) } else { r.below(10) } as u8) as char).collect()).collect();
        let n = nums.len() as f64;
        let t = |f: &dyn Fn(&str) -> i64| summarize(&bench(&cfg, || nums.iter().map(|s| f(s)).fold(0i64, |a, x| a.wrapping_add(x))).ns_per_iter).median / n;
        println!(
            "{:>8} {:>10.1} {:>10.1} {:>10.1}",
            digits,
            t(&|s| s.parse::<i64>().unwrap()),
            t(&|s| scalar_i64(s.as_bytes()).unwrap()),
            t(&|s| swar_i64(s.as_bytes()).unwrap())
        );
    }

    println!("\n== 3. End to end: 30 M of CSV (5 fields: three integers, a name, a comment) to columns, MB/s of input ==");
    println!("{:>14} {:>14} {:>14} {:>9}", "quoted fields", "scalar + std", "best + SWAR", "speedup");
    for pct in [0u64, 30] {
        let buf = csv(400_000, pct, 2);
        let n = buf.len();
        let load = |idx: Vec<u32>, swar: bool| -> usize {
            let t = fields(&buf, &idx, 5).unwrap();
            let (mut a, mut b, mut c) = (Vec::with_capacity(t.rows), Vec::with_capacity(t.rows), Vec::with_capacity(t.rows));
            for row in 0..t.rows {
                let p = |col: usize| -> i64 {
                    let f = t.field(&buf, row, col);
                    if swar {
                        swar_i64(f).unwrap()
                    } else {
                        std::str::from_utf8(f).unwrap().parse::<i64>().unwrap()
                    }
                };
                a.push(p(0));
                b.push(p(1));
                c.push(p(2));
            }
            black_box((&a, &b, &c));
            t.rows
        };
        assert_eq!(load(index::scalar(&buf), false), 400_000);
        let slow = gbps(&cfg, n, || load(index::scalar(&buf), false)) * 1000.0;
        let fast = gbps(&cfg, n, || load(index::best(&buf), true)) * 1000.0;
        println!("{:>13}% {:>14.0} {:>14.0} {:>8.2}x", pct, slow, fast, fast / slow);
    }
    println!("\nstage split at 0% quoted, best path (ms for 400 k rows):");
    let buf = csv(400_000, 0, 2);
    let ms = |f: &mut dyn FnMut()| {
        let t = std::time::Instant::now();
        f();
        t.elapsed().as_secs_f64() * 1000.0
    };
    let mut idx = vec![];
    let t_idx = ms(&mut || idx = index::best(&buf));
    let mut tab = None;
    let t_fields = ms(&mut || tab = Some(fields(&buf, &idx, 5).unwrap()));
    let tab = tab.unwrap();
    let t_parse = ms(&mut || {
        let mut s = 0i64;
        for row in 0..tab.rows {
            for col in 0..3 {
                s = s.wrapping_add(swar_i64(tab.field(&buf, row, col)).unwrap());
            }
        }
        black_box(s);
    });
    println!("  index {t_idx:.1}, cut fields {t_fields:.1}, parse integers {t_parse:.1}");
}
