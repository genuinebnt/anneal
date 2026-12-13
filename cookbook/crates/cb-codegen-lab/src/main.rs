//! Every table of the lab. `cargo run --release -p cb-codegen-lab` (about a minute, most of it building small projects).

use std::time::Duration;

use codegen_lab::builds::{Build, Setup, has_avx2};
use codegen_lab::dispatch::*;
use codegen_lab::{bce::*, facts_for, inline::*, symbol_sizes};
use perf_measure::asm::{Options, compile};
use perf_measure::harness::{Config, bench};
use perf_measure::rng::Rng;

fn heading(s: &str) {
    println!("\n== {s} ==");
}

fn ns(cfg: &Config, per: f64, f: impl FnMut() -> u64) -> f64 {
    bench(cfg, f).summary().median / per
}

fn main() {
    let cfg = Config { warmup: Duration::from_millis(100), samples: 21, target_sample: Duration::from_millis(10) };

    heading("1. Bounds checks (16,384 elements, in cache, ns per element)");
    let mut r = Rng(1);
    let v: Vec<u32> = (0..16_384).map(|_| r.next_u64() as u32).collect();
    let idx: Vec<u32> = (0..16_384).map(|_| r.below(16_384) as u32).collect();
    let n = v.len();
    let facts: Vec<_> = facts_for(include_str!("../snippets/bce.rs"), &["bce_indexed", "bce_prefix", "bce_iter", "bce_chunks", "bce_gather_checked", "bce_gather_unchecked", "bce_gather_clamped"]);
    let timings: Vec<f64> = vec![
        ns(&cfg, n as f64, || bce_indexed(&v, n) as u64),
        ns(&cfg, n as f64, || bce_prefix(&v, n) as u64),
        ns(&cfg, n as f64, || bce_iter(&v, n) as u64),
        ns(&cfg, n as f64, || bce_chunks(&v, n) as u64),
        ns(&cfg, n as f64, || bce_gather_checked(&v, &idx) as u64),
        ns(&cfg, n as f64, || unsafe { bce_gather_unchecked(&v, &idx) } as u64),
        ns(&cfg, n as f64, || bce_gather_clamped(&v, &idx) as u64),
    ];
    println!("{:<22} {:>8} {:>13} {:>8} {:>9}", "function", "ns/elem", "check call", "simd", "instrs");
    for ((name, f), t) in facts.iter().zip(&timings) {
        println!("{name:<22} {t:>8.3} {:>13} {:>8} {:>9}", f.calls.iter().any(|c| c.contains("panic_bounds_check")), f.simd, f.instructions);
    }

    heading("2. Inlining (10,000 elements, ns per element)");
    let w: Vec<u32> = (0..10_000).map(|_| r.next_u64() as u32).collect();
    let f = facts_for(include_str!("../snippets/inline.rs"), &["inl_hash_never", "inl_hash_always", "inl_hash_default", "inl_digit_inline", "inl_digit_cold"]);
    let t = [ns(&cfg, 1e4, || inl_hash_never(&w) as u64), ns(&cfg, 1e4, || inl_hash_always(&w) as u64), ns(&cfg, 1e4, || inl_hash_default(&w) as u64)];
    for (i, name) in ["never", "always", "default (no hint)"].iter().enumerate() {
        println!("{name:<20} {:>7.3} ns/elem, {:>3} instructions, calls {}", t[i], f[i].1.instructions, f[i].1.calls.len());
    }
    println!("error path inline: {} instructions; behind #[cold]: {} instructions", f[3].1.instructions, f[4].1.instructions);

    heading("3. Dispatch (1,000,000 shapes, ns per shape)");
    let mix = mixed(1_000_000, 7);
    let grp = grouped(&mix);
    let (dm, dg) = (boxed(&mix), boxed(&grp));
    let squares: Vec<Square> = (0..1_000_000u32).map(|i| Square(1 + i % 1000)).collect();
    let rows: [(&str, f64); 6] = [
        ("generic, one type", ns(&cfg, 1e6, || dsp_total_square(&squares))),
        ("enum, mixed order", ns(&cfg, 1e6, || dsp_total_enum(&mix))),
        ("enum, grouped by kind", ns(&cfg, 1e6, || dsp_total_enum(&grp))),
        ("dyn, mixed order", ns(&cfg, 1e6, || dsp_total_dyn(&dm))),
        ("dyn, grouped by kind", ns(&cfg, 1e6, || dsp_total_dyn(&dg))),
        ("dyn, one type", {
            let one: Vec<Box<dyn Shape>> = (0..1_000_000u32).map(|i| Box::new(Square(1 + i % 1000)) as Box<dyn Shape>).collect();
            ns(&cfg, 1e6, || dsp_total_dyn(&one))
        }),
    ];
    for (name, t) in rows {
        println!("{name:<24} {t:>7.2}");
    }

    heading("4. Monomorphization (instructions)");
    let asm = compile(include_str!("../snippets/mono.rs"), &Options::default()).unwrap();
    for (label, needle) in [("generic, big body", "read_bloated"), ("inner fn", "read_inner"), ("inner fn + inline(never)", "read_never")] {
        let s = symbol_sizes(&asm, needle);
        println!("{label:<26} {:>2} functions, {:>4} instructions in total", s.len(), s.iter().map(|x| x.1).sum::<usize>());
    }
    println!("shared body (`inner`): {} instructions", symbol_sizes(&asm, "5inner").iter().map(|x| x.1).max().unwrap_or(0));

    heading("5. Builds (a two-crate project; each row is a real cargo build)");
    let setup = Setup::new("demo").expect("temp dir");
    let mut rows: Vec<Result<Build, String>> = vec![setup.lto("off"), setup.lto("thin"), setup.lto("fat")];
    rows.push(setup.target_cpu("x86-64"));
    if has_avx2() {
        rows.push(setup.target_cpu("x86-64-v3"));
    }
    rows.push(setup.pgo());
    println!("{:<22} {:>8} {:>10} {:>10} {:>10}", "build", "build s", "mix ms", "dot ms", "classify ms");
    for row in rows {
        match row {
            Ok(b) => println!("{:<22} {:>8.1} {:>10.2} {:>10.2} {:>10.2}", b.name, b.build_secs, b.mix * 1e3, b.dot * 1e3, b.classify * 1e3),
            Err(e) => println!("(a build failed: {})", e.lines().next().unwrap_or("")),
        }
    }
}
