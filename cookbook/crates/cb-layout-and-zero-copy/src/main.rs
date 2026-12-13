//! Every table of the lab. `cargo run --release -p cb-layout-and-zero-copy` (about 40 seconds).

use layout_zero_copy::cast::*;
use layout_zero_copy::layout::{niches, structs};
use layout_zero_copy::records::*;
use layout_zero_copy::smallstr::SmallStr;
use layout_zero_copy::soa::*;
use layout_zero_copy::utf8::*;
use layout_zero_copy::ns_per;
use perf_measure::alloc::{measure, CountingAlloc};
use std::hint::black_box;

#[global_allocator]
static A: CountingAlloc = CountingAlloc;

fn heading(s: &str) {
    println!("\n== {s} ==");
}

fn main() {
    heading("1. Layout (size, alignment, offsets)");
    for r in structs() {
        println!("{:<36} size {:>2} align {} offsets {:?}", r.name, r.size, r.align, r.offsets);
    }
    println!("{:<14} {:>6} {:>12}", "T", "T", "Option<T>");
    for (n, t, o) in niches() {
        println!("{n:<14} {t:>6} {o:>12}");
    }

    heading("2. Array of structs against struct of arrays (value of orders at or above a price)");
    println!("{:>12} {:>10} {:>10} {:>12} {:>10}", "orders", "AoS 48 B", "SoA", "hot pair 8 B", "AoS/SoA");
    for n in [1usize << 12, 1 << 16, 1 << 21] {
        let b = make(n, 1);
        let a = ns_per(n as f64, || value_aos(black_box(&b.aos), 5000));
        let s = ns_per(n as f64, || value_soa(black_box(&b.prices), black_box(&b.qtys), 5000));
        let h = ns_per(n as f64, || value_hot(black_box(&b.hot), 5000));
        println!("{n:>12} {a:>8.3}ns {s:>8.3}ns {h:>10.3}ns {:>9.1}x", a / s);
    }

    heading("3. Small strings (1,000,000 identifiers such as `user-482113`)");
    let ids: Vec<String> = (0..1_000_000u32).map(|i| format!("user-{}", i * 7 % 1_000_003)).collect();
    let (v1, c1) = measure(|| ids.to_vec());
    let (v2, c2) = measure(|| ids.iter().map(|s| SmallStr::new(s)).collect::<Vec<SmallStr>>());
    let t1 = ns_per(1e6, || ids.to_vec());
    let t2 = ns_per(1e6, || ids.iter().map(|s| SmallStr::new(s)).collect::<Vec<SmallStr>>());
    let r1 = ns_per(1e6, || v1.iter().map(|s| { let b = s.as_str().as_bytes(); b.len() + b[b.len() - 1] as usize }).sum::<usize>());
    let r2 = ns_per(1e6, || v2.iter().map(|s| { let b = s.as_str().as_bytes(); b.len() + b[b.len() - 1] as usize }).sum::<usize>());
    println!("{:<10} {:>14} {:>14} {:>12} {:>12}", "type", "build ns/item", "allocs/item", "read ns/item", "bytes/item");
    println!("{:<10} {t1:>14.1} {:>14.2} {r1:>12.2} {:>12.1}", "String", c1.allocs as f64 / 1e6, c1.bytes as f64 / 1e6);
    println!("{:<10} {t2:>14.1} {:>14.2} {r2:>12.2} {:>12.1}", "SmallStr", c2.allocs as f64 / 1e6, c2.bytes as f64 / 1e6);
    drop((v1, v2));

    heading("4. Parsing 200,000 lines of `ts,side,price,qty,symbol`");
    let text = lines(200_000, 1);
    let bytes = text.as_bytes();
    println!("{:<12} {:>12} {:>14} {:>12}", "parser", "ns per line", "allocs per line", "MB/s");
    for (name, f) in [("owning", 0), ("borrowing", 1), ("bytes", 2)] {
        let run = |f: i32| match f {
            0 => run_owned(black_box(&text)),
            1 => run_borrowed(black_box(&text)),
            _ => run_bytes(black_box(bytes)),
        };
        let (_, c) = measure(|| run(f));
        let ns = ns_per(200_000.0, || run(f));
        println!("{name:<12} {ns:>12.1} {:>14.2} {:>12.0}", c.allocs as f64 / 200_000.0, bytes.len() as f64 / 200_000.0 / ns * 1e3);
    }

    heading("5. Reading 1,000,000 binary records (16 bytes each)");
    let mut r = perf_measure::rng::Rng(5);
    let recs: Vec<Wire> = (0..1_000_000).map(|i| Wire { ts: i, price: r.below(100_000) as u32, qty: r.below(10_000) as u32 }).collect();
    let file = AlignedBytes::from_bytes(&encode_wire(&recs));
    let total = |v: &[Wire]| v.iter().map(|w| w.price as u64 * w.qty as u64).sum::<u64>();
    println!("{:<34} {:>12} {:>14}", "method", "ns per record", "allocs per file");
    let (_, c) = measure(|| total(try_cast_slice::<Wire>(file.as_bytes()).unwrap()));
    let ns = ns_per(1e6, || total(try_cast_slice::<Wire>(black_box(file.as_bytes())).unwrap()));
    println!("{:<34} {ns:>12.2} {:>14}", "cast in place", c.allocs);
    let (_, c) = measure(|| total(&read_unaligned_all::<Wire>(file.as_bytes()).unwrap()));
    let ns = ns_per(1e6, || total(&read_unaligned_all::<Wire>(black_box(file.as_bytes())).unwrap()));
    println!("{:<34} {ns:>12.2} {:>14}", "read_unaligned into a Vec", c.allocs);
    let (_, c) = measure(|| total(&decode_wire(file.as_bytes()).unwrap()));
    let ns = ns_per(1e6, || total(&decode_wire(black_box(file.as_bytes())).unwrap()));
    println!("{:<34} {ns:>12.2} {:>14}", "from_le_bytes per field into a Vec", c.allocs);

    heading("6. UTF-8 validation (1 MiB, GB/s)");
    let n = 1 << 20;
    let ascii = ascii_text(n, 1);
    let mixed = mixed_text(n, 1);
    let mut bad = ascii.clone();
    *bad.last_mut().unwrap() = 0xff;
    println!("{:<18} {:>10} {:>10} {:>14}", "method", "ASCII", "mixed", "bad last byte");
    type Check = fn(&[u8]) -> bool;
    let methods: [(&str, Check); 3] = [("naive byte loop", validate_naive), ("std from_utf8", std_check), ("ascii first", ascii_first)];
    for (name, f) in methods {
        let g = |d: &[u8]| d.len() as f64 / ns_per(1.0, || f(black_box(d)));
        println!("{name:<18} {:>10.2} {:>10.2} {:>14.2}", g(&ascii), g(&mixed), g(&bad));
    }
}
