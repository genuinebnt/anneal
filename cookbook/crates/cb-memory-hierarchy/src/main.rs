//! Every table of the lab. `cargo run --release -p cb-memory-hierarchy` (about two minutes; the ladder runs to 1 GiB).

use memory_hierarchy::chase::{find_steps, Ring};
use memory_hierarchy::icache::{body_size, call_cycle};
use memory_hierarchy::pages::*;
use memory_hierarchy::sorted::*;
use memory_hierarchy::stride::{array, sum_stride};
use memory_hierarchy::{ns_per, sharing};
use std::hint::black_box;

fn heading(s: &str) {
    println!("\n== {s} ==");
}

fn human(b: usize) -> String {
    if b >= 1 << 30 {
        format!("{} GiB", b >> 30)
    } else if b >= 1 << 20 {
        format!("{:.1} MiB", b as f64 / (1 << 20) as f64)
    } else {
        format!("{:.0} KiB", b as f64 / 1024.0)
    }
}

fn main() {
    heading("1. Latency ladder (pointer chase, one node per 64-byte line)");
    let mut sizes = Vec::new();
    let mut s = 8 << 10;
    while s <= 1 << 30 {
        sizes.push(s);
        sizes.push(s + s / 2);
        s *= 2;
    }
    sizes.retain(|&b| b <= 1 << 30);
    let mut curve = Vec::new();
    println!("{:>10} {:>12}", "size", "ns per step");
    for b in sizes {
        let ring = Ring::new(b, 1);
        let steps = (1usize << 20).min(ring.len() * 8).max(1 << 16);
        let ns = ns_per(steps as f64, || ring.walk(black_box(steps)));
        println!("{:>10} {ns:>12.2}", human(ring.bytes()));
        curve.push((ring.bytes(), ns));
    }
    let edges = find_steps(&curve, 2.0);
    println!("steps up after: {}", edges.iter().map(|&b| human(b)).collect::<Vec<_>>().join(", "));

    heading("2. Stride (256 MiB array, 4,194,304 reads, ns per read)");
    let v = array();
    println!("{:>10} {:>12} {:>16}", "stride", "bytes", "ns per read");
    for stride in [1usize, 2, 4, 8, 16, 32, 64] {
        let ns = ns_per((1 << 22) as f64, || sum_stride(black_box(&v), stride, 1 << 22));
        println!("{stride:>10} {:>12} {ns:>16.3}", stride * 4);
    }
    drop(v);

    heading("3. First touch (one write per 4 KiB page)");
    for pages in [1000usize, 10_000, 100_000] {
        match touch_twice(pages) {
            Ok(t) => println!("{pages:>7} pages: first {:>8.0} ns/page ({} faults), second {:>6.1} ns/page", t.first_ns_per_page, t.faults, t.second_ns_per_page),
            Err(e) => println!("{pages}: {e}"),
        }
    }

    heading("4. TLB reach (pointer chase, one node per page)");
    println!("{:>8} {:>10} {:>14} {:>14}", "pages", "size", "4 KiB pages", "madvise huge");
    for pages in [16usize, 64, 256, 1024, 4096, 16384, 65536, 262_144] {
        let mut plain = PageRing::new(pages, false, 1).unwrap();
        let a = ns_per(1e5, || plain.walk(100_000));
        let mut huge = PageRing::new(pages, true, 1).unwrap();
        let b = ns_per(1e5, || huge.walk(100_000));
        if pages == 262_144 {
            println!("(at 1 GiB the huge ring is backed by {} of huge pages)", human(huge.huge_bytes() as usize));
        }
        println!("{pages:>8} {:>10} {a:>11.2} ns {b:>11.2} ns", human(pages * PAGE));
    }

    heading("5. read(2) against mmap (256 MiB file, in the page cache)");
    let path = std::env::temp_dir().join("mh-file");
    write_file(&path, 256 << 20).unwrap();
    let a = ns_per(1e6, || sum_by_read(&path).unwrap());
    let b = ns_per(1e6, || sum_by_mmap(&path, false).unwrap());
    let c = ns_per(1e6, || sum_by_mmap(&path, true).unwrap());
    println!("read into a 1 MiB buffer: {a:.1} ms; mmap, faults on touch: {b:.1} ms; mmap with populate: {c:.1} ms");
    let _ = std::fs::remove_file(&path);

    heading("6. Instruction footprint (distinct 60-term functions called in a loop, ns per call)");
    let exe = std::env::current_exe().unwrap();
    let size = body_size(&exe);
    println!("median function size: {} bytes", size.map_or("unknown".into(), |s| s.to_string()));
    println!("{:>10} {:>12} {:>12}", "functions", "footprint", "ns per call");
    for d in [1usize, 4, 16, 32, 64, 128, 256, 512, 1024] {
        let ns = ns_per(1e5, || call_cycle(d, 100_000, black_box(1)));
        let fp = size.map_or("-".into(), |s| human(s as usize * d));
        println!("{d:>10} {fp:>12} {ns:>12.2}");
    }

    heading("7. False sharing (each thread increments its own counter, ns per increment)");
    println!("{:>8} {:>14} {:>14}", "threads", "same line", "own line");
    for t in 1..=4usize {
        let (p, _) = sharing::ns_packed(t, 20_000_000);
        let (q, _) = sharing::ns_padded(t, 20_000_000);
        println!("{t:>8} {p:>11.2} ns {q:>11.2} ns");
    }

    heading("8. Sorted against unsorted (32,768 bytes, ns per element)");
    let d = data(1 << 15, 1);
    let mut sorted = d.clone();
    sorted.sort_unstable();
    let n = d.len() as f64;
    println!("branchy, random order: {:.3}", ns_per(n, || sum_big_branchy(black_box(&d))));
    println!("branchy, sorted:       {:.3}", ns_per(n, || sum_big_branchy(black_box(&sorted))));
    println!("branchless, random:    {:.3}", ns_per(n, || sum_big_branchless(black_box(&d))));
    println!("branchless, sorted:    {:.3}", ns_per(n, || sum_big_branchless(black_box(&sorted))));
}
