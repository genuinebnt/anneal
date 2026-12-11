//! Every table of the lab. `cargo run --release -p cb-microarch-lab` (about 40 seconds; valgrind runs add a few more).
//! `cb-microarch-lab work <n>` is the workload the valgrind table runs: one pass of the sum with `n` accumulators.

use microarch_lab::branches::*;
use microarch_lab::chains::*;
use microarch_lab::memory::*;
use microarch_lab::{cycles, ghz, mca, ns_per, valgrind};
use std::hint::black_box;

const N: usize = 1 << 14; // 16,384 elements, 128 KB: in the L2 cache, not in the register file

fn data_f64() -> Vec<f64> {
    (0..N).map(|i| 1.0 / (1.0 + i as f64)).collect()
}

fn sum_by(v: &[f64], n: usize) -> f64 {
    match n {
        1 => sum_f64::<1>(v),
        2 => sum_f64::<2>(v),
        4 => sum_f64::<4>(v),
        8 => sum_f64::<8>(v),
        16 => sum_f64::<16>(v),
        _ => unreachable!(),
    }
}

fn heading(s: &str) {
    println!("\n== {s} ==");
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.get(1).map(String::as_str) == Some("work") {
        let n: usize = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(1);
        let v = data_f64();
        let mut t = 0.0;
        for _ in 0..50 {
            t += sum_by(black_box(&v), n);
        }
        println!("{t}");
        return;
    }

    let g = ghz();
    heading("0. The clock");
    println!("calibrated from 64 dependent multiplies: {g:.2} GHz (no performance counters here, so every cycle count below is time times this)");

    let v = data_f64();
    heading("1. One chain or many (f64 sum, 16,384 elements)");
    println!("{:<14} {:>10} {:>14} {:>14}", "accumulators", "ns/elem", "cycles/elem", "mca cycles/elem");
    let have_mca = mca::available();
    for n in [1usize, 2, 4, 8, 16] {
        let ns = ns_per(N as f64, || sum_by(black_box(&v), n));
        let pred = if have_mca { mca::run(&mca::sum_f64_body(n), "sapphirerapids", 200).map(|r| format!("{:.2}", r.cycles_per_iteration() / n as f64)).unwrap_or("-".into()) } else { "(no llvm-mca)".into() };
        println!("{n:<14} {ns:>10.3} {:>14.2} {pred:>14}", cycles(ns, g));
    }
    let u: Vec<u64> = (0..N as u64).collect();
    let (u1, u8) = (ns_per(N as f64, || sum_u64::<1>(black_box(&u))), ns_per(N as f64, || sum_u64::<8>(black_box(&u))));
    println!("control, u64 sum: 1 accumulator {u1:.3} ns/elem, 8 accumulators {u8:.3} ns/elem (the compiler already vectorizes integers)");

    heading("2. Store forwarding (chain of store then load, 10,000 rounds)");
    let mut slot = 0u64;
    let same = ns_per(1e4, || forward_same(&mut slot, 10_000));
    let split = ns_per(1e4, || forward_split(&mut slot, 10_000));
    println!("one 8-byte store then an 8-byte load:   {:>6.2} cycles/round", cycles(same, g));
    println!("two 4-byte stores then an 8-byte load:  {:>6.2} cycles/round", cycles(split, g));

    heading("2. Loads across a cache line (chain of 10,000 loads)");
    let lines = Lines::default();
    println!("{:<8} {:>14} {:>16}", "offset", "crosses line", "cycles/load");
    for off in [0usize, 8, 56, 57, 60, 63, 64, 112] {
        let ns = ns_per(1e4, || load_chain(&lines, off, 10_000));
        println!("{off:<8} {:>14} {:>16.2}", crosses_line(off), cycles(ns, g));
    }

    heading("2. Branch predictor history (count ones with a kept branch, 65,536 bytes)");
    println!("{:<10} {:>10} {:>14}", "period", "ns/elem", "cycles/elem");
    let len = 1 << 16;
    for period in [2usize, 8, 64, 512, 4096, 16384, 32768, len] {
        let d = pattern(period, len, 11);
        let ns = ns_per(len as f64, || count_branchy(black_box(&d)));
        println!("{period:<10} {ns:>10.3} {:>14.2}", cycles(ns, g));
    }
    let d = pattern(len, len, 11);
    let bl = ns_per(len as f64, || count_branchless(black_box(&d)));
    println!("branchless, random data: {bl:.3} ns/elem");

    heading("2. Instruction counts under valgrind (50 passes of the sum)");
    if valgrind::available() {
        let exe = std::env::current_exe().unwrap();
        for n in [1usize, 8] {
            match valgrind::instructions(&exe, &["work", &n.to_string()]) {
                Ok(i) => println!("{n} accumulator(s): {i} instructions"),
                Err(e) => println!("{n} accumulator(s): {e}"),
            }
        }
    } else {
        println!("valgrind not installed");
    }
}
