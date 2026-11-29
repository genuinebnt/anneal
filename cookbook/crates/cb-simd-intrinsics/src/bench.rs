//! The benchmark: GB/s of every kernel in every variant on 16 MiB inputs, with the naive search, `std::str::from_utf8`
//! and the dispatched call for comparison. Each row also asserts that every variant returns the same result.

use std::hint::black_box;
use std::time::Instant;

use crate::{Kernels, Rng, best, validate_utf8};
fn best_of<R>(reps: usize, mut f: impl FnMut() -> R) -> (f64, R) {
    let mut best = f64::MAX;
    let mut out = None;
    for _ in 0..reps {
        let t = Instant::now();
        let r = black_box(f());
        best = best.min(t.elapsed().as_secs_f64());
        out = Some(r);
    }
    (best, out.unwrap())
}

fn bench_row<R: PartialEq + std::fmt::Debug>(
    name: &str,
    bytes: usize,
    vars: &[Kernels],
    mut f: impl FnMut(&Kernels) -> R,
) {
    let mut line = format!("{name:<22}");
    let (mut first, mut scalar_gbs, mut top) = (None, 0.0, 0.0f64);
    for k in vars {
        let (secs, r) = best_of(5, || f(k));
        match &first {
            None => first = Some(r),
            Some(e) => assert_eq!(&r, e, "{} {name}", k.name),
        }
        let gbs = bytes as f64 / secs / 1e9;
        if k.name == "scalar" {
            scalar_gbs = gbs;
        }
        top = top.max(gbs);
        line += &format!("{gbs:>10.1}");
    }
    println!("{line}   best/scalar = {:.1}x", top / scalar_gbs);
}

pub fn bench(vars: &[Kernels]) {
    const N: usize = 16 << 20; // 16 MiB per input: larger than L1/L2, so this measures streaming throughput
    let mut rng = Rng(12345);
    let ascii: Vec<u8> = (0..N).map(|_| (rng.next() as u8) & 0x7F).collect();
    let other: Vec<u8> = (0..N).map(|_| rng.next() as u8).collect();
    let u32s: Vec<u32> = (0..N / 4).map(|_| rng.next() as u32).collect();
    let fa: Vec<f32> = (0..N / 4).map(|_| rng.below(3) as f32).collect(); // 0..2: every partial sum < 2^24 stays exact
    let fb: Vec<f32> = (0..N / 4).map(|_| rng.below(2) as f32).collect();
    let mut out = vec![0u8; N];
    let mut hdr = format!("{:<22}", "GB/s (input bytes)");
    for k in vars {
        hdr += &format!("{:>10}", k.name);
    }
    println!("\n{hdr}");
    bench_row("sum_u8", N, vars, |k| (k.sum_u8)(&ascii));
    bench_row("sum_u32", N, vars, |k| (k.sum_u32)(&u32s));
    bench_row("sum_f32", N, vars, |k| (k.sum_f32)(&fa).to_bits());
    bench_row("dot_f32 (2 inputs)", 2 * N, vars, |k| {
        (k.dot_f32)(&fa, &fb).to_bits()
    });
    bench_row("max_u8", N, vars, |k| (k.max_u8)(&other));
    bench_row("find_byte (absent)", N, vars, |k| {
        (k.find_byte)(&ascii, 0xC3)
    });
    bench_row("count_byte", N, vars, |k| (k.count_byte)(&ascii, 0x41));
    bench_row("ascii_prefix", N, vars, |k| (k.ascii_prefix)(&ascii));
    bench_row("popcount", N, vars, |k| (k.popcount)(&other));
    bench_row("sat_add (r+r+w)", 3 * N, vars, |k| {
        (k.sat_add)(&ascii, &other, &mut out);
        out.iter().step_by(4099).map(|&b| b as u32).sum::<u32>()
    });
    // UTF-8: mostly-ASCII text with a few multi-byte characters per KiB, and pure ASCII
    let unit = "The quick brown fox jumps over the lazy dog; caf\u{e9} cr\u{e8}me br\u{fb}l\u{e9}e costs \u{20ac}5 and 100 bytes of plain text follow here. ";
    let text: String = unit.repeat(N / unit.len());
    let ascii_text = "all plain ascii text, nothing fancy here at all. ".repeat(N / 49);
    for (label, s) in [
        ("utf8 mostly-ASCII", &text),
        ("utf8 pure ASCII", &ascii_text),
    ] {
        bench_row(label, s.len(), vars, |k| validate_utf8(k, s.as_bytes()));
        let (secs, ok) = best_of(5, || std::str::from_utf8(black_box(s.as_bytes())).is_ok());
        assert!(ok);
        println!(
            "{:<22}{:>10.1}   (std::str::from_utf8, for comparison)",
            "",
            s.len() as f64 / secs / 1e9
        );
    }
    let (secs, p) = best_of(5, || ascii.iter().position(|&b| b == 0xC3));
    assert_eq!(p, None);
    println!(
        "{:<22}{:>10.1}   (iter().position, the naive search, for comparison)",
        "find_byte",
        N as f64 / secs / 1e9
    );
    let b = best();
    let (secs, v) = best_of(5, || (b.find_byte)(&ascii, 0xC3));
    assert_eq!(v, None);
    println!(
        "{:<22}{:>10.1}   (through the OnceLock dispatch table: '{}')",
        "find_byte dispatched",
        N as f64 / secs / 1e9,
        b.name
    );
}
