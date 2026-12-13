//! Three tables: UTF-8 validation, substring search, and the portable kernels under this build's `-C target-cpu`.
//! Run `cargo run --release -p cb-simd-text`, or `./target_cpu.sh` to see the last table under four settings.

use simd_text::{ns_per, portable, search, utf8, Rng};
use std::hint::black_box;

fn words(rng: &mut Rng, bytes: usize) -> Vec<u8> {
    const VOCAB: &[&str] = &[
        "the", "of", "and", "to", "in", "is", "that", "it", "for", "with", "as", "on", "this", "by", "from", "at", "which", "or", "an", "be", "are", "was", "have",
        "memory", "cache", "branch", "vector", "kernel", "thread", "buffer", "latency", "bandwidth", "pipeline", "register", "compiler", "instruction",
    ];
    let mut v = Vec::with_capacity(bytes + 16);
    while v.len() < bytes {
        v.extend_from_slice(VOCAB[rng.below(VOCAB.len() as u64) as usize].as_bytes());
        v.push(if rng.below(12) == 0 { b'\n' } else { b' ' });
    }
    v.truncate(bytes);
    v
}

fn repeat_text(unit: &str, bytes: usize) -> Vec<u8> {
    let mut v = unit.repeat(bytes / unit.len() + 1).into_bytes();
    // cut at a character boundary so the input stays valid
    let mut n = bytes;
    while n > 0 && (v[n] & 0xC0) == 0x80 {
        n -= 1;
    }
    v.truncate(n);
    v
}

fn gbs(bytes: usize, ns: f64) -> f64 {
    bytes as f64 / ns
}

fn utf8_table() {
    println!("== UTF-8 validation, GB/s (higher is better) ==");
    let n = 4 << 20;
    let mut rng = Rng(1);
    let ascii = words(&mut rng, n);
    let latin = repeat_text("caf\u{e9} cr\u{e8}me br\u{fb}l\u{e9}e, na\u{ef}ve fa\u{e7}ade. The quick brown fox jumps over the lazy dog. ", n);
    let greek = repeat_text("\u{3b1}\u{3b2}\u{3b3}\u{3b4}\u{3b5} \u{3b6}\u{3b7}\u{3b8}\u{3b9}\u{3ba} ", n);
    let cjk = repeat_text("\u{4e2d}\u{6587}\u{6587}\u{672c}\u{5185}\u{5bb9}\u{ff0c}\u{9a8c}\u{8bc1}\u{901f}\u{5ea6}\u{3002}", n);
    let emoji = repeat_text("\u{1f600}\u{1f680}\u{1f9ea}\u{10348}", n);
    println!("{:<22}{:>8}{:>9}{:>8}{:>12}{:>9}", "input", "std", "branchy", "model", "simd_full", "simd");
    for (name, d) in [("ascii words", &ascii), ("latin, 1 in 10 accents", &latin), ("greek, 2 bytes", &greek), ("cjk, 3 bytes", &cjk), ("emoji, 4 bytes", &emoji)] {
        let row: Vec<f64> = [utf8::validate_std, utf8::validate_branchy, utf8::validate_model, utf8::validate_simd_full, utf8::validate_simd]
            .iter()
            .map(|f| {
                assert!(f(d), "{name}");
                gbs(d.len(), ns_per(1.0, || f(black_box(d))))
            })
            .collect();
        println!("{:<22}{:>8.2}{:>9.2}{:>8.2}{:>12.2}{:>9.2}", name, row[0], row[1], row[2], row[3], row[4]);
    }
    println!("simd available: {}\n", utf8::simd_available());
}

fn search_table() {
    println!("== Substring search over 4 MiB, GB/s of haystack scanned (higher is better) ==");
    let n = 4 << 20;
    let mut rng = Rng(2);
    let text = words(&mut rng, n);
    // Needles that do not occur, so every method must scan the whole haystack. `z` and `q` are rare in the text.
    let needles: [(&str, &[u8]); 4] = [("3 bytes, no match", b"zqx"), ("8 bytes, no match", b"bandwidz"), ("24 bytes, no match", b"the memory cache branchz!"), ("40 bytes, no match", b"instruction latency vector kernel thx")];
    println!("{:<22}{:>8}{:>8}{:>8}{:>10}{:>11}", "needle", "naive", "std", "rare", "first+last", "(128-bit)");
    let ts = std::str::from_utf8(&text).unwrap();
    for (name, nd) in needles {
        assert_eq!(search::find_naive(&text, nd), None);
        let ns = std::str::from_utf8(nd).unwrap();
        let t = [
            ns_per(1.0, || search::find_naive(black_box(&text), black_box(nd))),
            ns_per(1.0, || search::find_std(black_box(ts), black_box(ns))),
            ns_per(1.0, || search::find_rare(black_box(&text), black_box(nd))),
            ns_per(1.0, || search::find_first_last(black_box(&text), black_box(nd))),
            #[cfg(target_arch = "x86_64")]
            ns_per(1.0, || search::find_first_last_128(black_box(&text), black_box(nd))),
        ];
        println!("{:<22}{:>8.2}{:>8.2}{:>8.2}{:>10.2}{:>11.2}", name, gbs(n, t[0]), gbs(n, t[1]), gbs(n, t[2]), gbs(n, t[3]), t.get(4).map_or(0.0, |&x| gbs(n, x)));
    }
    // The input that beats first-and-last: every position matches both end bytes, and no position matches the rest.
    let same = vec![b'a'; n];
    let mut nd = vec![b'a'; 24];
    nd[11] = b'b';
    let t = [
        ns_per(1.0, || search::find_naive(black_box(&same), black_box(&nd))),
        ns_per(1.0, || search::find_rare(black_box(&same), black_box(&nd))),
        ns_per(1.0, || search::find_first_last(black_box(&same), black_box(&nd))),
    ];
    println!("\nadversarial: haystack is all 'a', needle is 'a' x11, 'b', 'a' x12 (first and last byte match everywhere)");
    println!("  naive {:.2}   rare {:.2}   first+last {:.2}   GB/s", gbs(n, t[0]), gbs(n, t[1]), gbs(n, t[2]));
    println!("  the rare byte 'b' never occurs, so `rare` reads the haystack once; first+last verifies at every offset\n");
}

fn target_cpu_table() {
    println!("== Portable kernels under this build's target features ==");
    let feats: Vec<String> = portable::build_features().iter().map(|(n, on)| format!("{n}={}", if *on { "yes" } else { "no" })).collect();
    println!("build: {}", feats.join(" "));
    let mut rng = Rng(3);
    println!("{:<14}{:>16}{:>16}   (ns per element)", "kernel", "4,096 (in L1)", "4M (in memory)");
    for &(label, n) in &[("small", 4096usize), ("large", 4 << 20)] {
        let _ = label;
        let _ = n;
    }
    let sizes = [4096usize, 4 << 20];
    let row = |name: &str, f: &dyn Fn(usize) -> f64| {
        let v: Vec<f64> = sizes.iter().map(|&n| f(n)).collect();
        println!("{:<14}{:>16.3}{:>16.3}", name, v[0], v[1]);
    };
    let bytes: Vec<Vec<u8>> = sizes.iter().map(|&n| (0..n).map(|_| rng.next() as u8).collect()).collect();
    let words64: Vec<Vec<u64>> = sizes.iter().map(|&n| (0..n).map(|_| rng.next()).collect()).collect();
    let f32s: Vec<Vec<f32>> = sizes.iter().map(|&n| (0..n).map(|i| (i % 97) as f32).collect()).collect();
    let idx = |n: usize| if n == 4096 { 0 } else { 1 };
    row("sum_u8", &|n| ns_per(n as f64, || portable::sum_u8(black_box(&bytes[idx(n)]))));
    row("count_byte", &|n| ns_per(n as f64, || portable::count_byte(black_box(&bytes[idx(n)]), 7)));
    row("sat_add", &|n| {
        let mut out = vec![0u8; n];
        ns_per(n as f64, || portable::sat_add(black_box(&bytes[idx(n)]), black_box(&bytes[idx(n)]), &mut out))
    });
    row("popcount", &|n| ns_per(n as f64, || portable::popcount(black_box(&words64[idx(n)]))));
    row("axpy (fma)", &|n| {
        let mut y = vec![1.0f32; n];
        ns_per(n as f64, || portable::axpy_fma(0.5, black_box(&f32s[idx(n)]), &mut y))
    });
    row("axpy (plain)", &|n| {
        let mut y = vec![1.0f32; n];
        ns_per(n as f64, || portable::axpy_plain(0.5, black_box(&f32s[idx(n)]), &mut y))
    });
}

fn main() {
    println!("arch = {}\n", std::env::consts::ARCH);
    let which = std::env::args().nth(1).unwrap_or_default();
    if which.is_empty() || which == "utf8" {
        utf8_table();
    }
    if which.is_empty() || which == "search" {
        search_table();
    }
    if which.is_empty() || which == "target" {
        target_cpu_table();
    }
}
