//! The measurements: speed-up against the Amdahl prediction, the skew table, and parallel sorts with exchange
//! traffic. Each one still asserts that the answer is right; the timings are printed, never asserted.

use std::thread;
use std::time::Instant;

use crate::exchange::{broadcast_join_sum, gather_merge_sort, sample_sort};
use crate::hash_build::Mode;
use crate::queries::{Query, run_oracle, run_parallel};
use crate::skew::skew_run;
use crate::tables::{Rng, gen_db};

fn best_of<T>(n: usize, mut f: impl FnMut() -> (T, f64)) -> (T, f64, f64) {
    let mut best: Option<(T, f64, f64)> = None;
    for _ in 0..n {
        let t = Instant::now();
        let (v, serial) = f();
        let el = t.elapsed().as_secs_f64();
        if best.as_ref().is_none_or(|b| el < b.1) {
            best = Some((v, el, serial));
        }
    }
    best.unwrap()
}

fn amdahl(s: f64, n: usize) -> f64 {
    1.0 / (s + (1.0 - s) / n as f64)
}

pub fn scaling_tables() {
    let mut rng = Rng(0x5CA1_AB1E_0720_0003);
    let db = gen_db(&mut rng, 600_000, false);
    println!(
        "\nscaling on {} lineitem rows ({} orders), best of 3; serial = seconds spent single-threaded inside the run",
        db.li.orderkey.len(),
        db.ord.date.len()
    );
    let cores = thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(1);
    println!(
        "available cores: {cores}  (speed-ups cap there; the oracle checks above do not depend on it)"
    );
    let cases = [
        ("Q1 scan+agg      ", Query::Q1 { cut: 2000 }),
        (
            "Q3 build=serial  ",
            Query::Q3 {
                seg: 1,
                date: 1200,
                mode: Mode::Serial,
            },
        ),
        (
            "Q3 build=striped ",
            Query::Q3 {
                seg: 1,
                date: 1200,
                mode: Mode::Striped,
            },
        ),
        (
            "Q3 build=partitnd",
            Query::Q3 {
                seg: 1,
                date: 1200,
                mode: Mode::Partitioned,
            },
        ),
    ];
    for (name, q) in cases {
        let want = run_oracle(&db, q);
        println!("{name}  workers  time_ms  speedup  serial_ms  amdahl_pred");
        let mut t1 = 0.0;
        let mut s_frac = 0.0;
        for w in [1, 2, 4, 8] {
            let (ans, t, ser) = best_of(3, || {
                let (a, s) = run_parallel(&db, q, w);
                (a, s.build + s.merge)
            });
            assert_eq!(ans, want);
            if w == 1 {
                t1 = t;
                s_frac = (ser / t).min(1.0); // serial fraction measured at 1 worker
            }
            println!(
                "{:>19}  {w:>5}  {:>7.1}  {:>6.2}x  {:>9.2}  {:>9.2}x",
                "",
                t * 1e3,
                t1 / t,
                ser * 1e3,
                amdahl(s_frac, w)
            );
        }
    }
}

pub fn skew_table() {
    let n = 400_000;
    println!(
        "\nskew: first 1/16 of rows cost 100x more; imbalance = max busy / mean busy per worker"
    );
    println!(
        "{:<8} {:>7} {:>9} {:>10} {:>8} {:>8}",
        "kind", "workers", "wall_ms", "imbalance", "morsels", "steals"
    );
    let want = skew_run("static", 1, n).result;
    for w in [4, 8] {
        for kind in ["static", "dynamic", "steal"] {
            let r = skew_run(kind, w, n);
            assert_eq!(r.result, want, "{kind} must compute the same answer");
            println!(
                "{kind:<8} {w:>7} {:>9.1} {:>10.2} {:>8} {:>8}",
                r.wall * 1e3,
                r.imbalance,
                r.morsels,
                r.steals
            );
        }
    }
}

pub fn sort_and_exchange_demo() {
    let mut rng = Rng(0x1234_5678_0720_0004);
    let data: Vec<u64> = (0..2_000_000).map(|_| rng.next() % 1_000_000_007).collect();
    let mut want = data.clone();
    let t = Instant::now();
    want.sort_unstable();
    println!(
        "\nparallel sort of {} u64 (serial sort_unstable {:.1} ms)",
        data.len(),
        t.elapsed().as_secs_f64() * 1e3
    );
    println!("{:<14} {:>7} {:>9}", "algorithm", "workers", "time_ms");
    for w in [2, 4, 8] {
        for (name, f) in [
            ("sample sort", sample_sort as fn(&[u64], usize) -> Vec<u64>),
            ("local+gather", gather_merge_sort),
        ] {
            let t = Instant::now();
            let got = f(&data, w);
            let el = t.elapsed().as_secs_f64();
            assert_eq!(got, want);
            println!("{name:<14} {w:>7} {:>9.1}", el * 1e3);
        }
    }
    // Exchange traffic: rows moved by broadcast vs shuffle for a small dimension and a large fact table.
    let db = gen_db(&mut rng, 100_000, false);
    let small: Vec<(u32, u32)> = (0..1000u32).map(|k| (k, 0)).collect();
    let consumers = 8;
    let (_, bm) = broadcast_join_sum(&db.li, &small, consumers);
    println!(
        "\nexchange traffic joining {} fact rows with {} dimension rows over {consumers} consumers:",
        db.li.orderkey.len(),
        small.len()
    );
    println!(
        "  broadcast: {bm} rows moved   shuffle both sides: {} rows moved",
        small.len() + db.li.orderkey.len()
    );
    assert!(
        bm < small.len() + db.li.orderkey.len(),
        "broadcasting the small side must be cheaper here"
    );
}
