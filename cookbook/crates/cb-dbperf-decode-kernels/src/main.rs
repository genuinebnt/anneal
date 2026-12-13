//! `cargo run --release -p cb-dbperf-decode-kernels` (about 60 seconds).

use dbperf_decode::dict::DictColumn;
use dbperf_decode::*;
use perf_measure::harness::{bench, Config};
use perf_measure::rng::Rng;
use perf_measure::stats::summarize;
use std::time::Duration;

/// Billions of values per second.
fn gvals(cfg: &Config, n: usize, f: impl FnMut() -> usize) -> f64 {
    n as f64 / summarize(&bench(cfg, f).ns_per_iter).median
}

const NEON_HEADING: &str = if cfg!(target_arch = "aarch64") { "vert NEON" } else { "-" };

/// The hand-written NEON decode of the interleaved layout; not a number (printed as NaN) where there is no NEON.
fn neon(cfg: &Config, n: usize, p: &vertical::Packed, base: u32, out: &mut Vec<u32>) -> f64 {
    #[cfg(target_arch = "aarch64")]
    return gvals(cfg, n, || {
        vertical::unpack_neon(p, base, out);
        out.len()
    });
    #[cfg(not(target_arch = "aarch64"))]
    {
        let _ = (cfg, n, p, base, out);
        f64::NAN
    }
}

fn main() {
    let cfg = Config { warmup: Duration::from_millis(100), samples: 10, target_sample: Duration::from_millis(40) };
    let mut rng = Rng(1);

    for (label, n) in [("64 Ki values (256 KiB output: in cache)", 1usize << 16), ("32 Mi values (128 MiB output: memory)", 1 << 25)] {
        println!("\n== 1. Bit unpacking, {label}: billions of values per second ==");
        println!("{:>5} {:>9} {:>9} {:>9} {:>9} {:>14}", "width", "naive", "unrolled", "vertical", NEON_HEADING, "packed bytes/v");
        let widths: &[u32] = if n > 1 << 20 { &[4, 12] } else { &[1, 3, 4, 7, 8, 12, 16, 20, 24, 32] };
        for &w in widths {
            let v: Vec<u32> = (0..n).map(|_| (rng.next_u64() as u32) & mask(w)).collect();
            let h = horizontal::pack(&v, w);
            let vp = vertical::pack(&v, w);
            let mut out = Vec::with_capacity(n);
            let a = gvals(&cfg, n, || { horizontal::unpack_naive(&h, n, w, &mut out); out.len() });
            let b = gvals(&cfg, n, || { horizontal::unpack_unrolled(&h, n, w, &mut out); out.len() });
            let c = gvals(&cfg, n, || { vertical::unpack(&vp, 0, &mut out); out.len() });
            let d = neon(&cfg, n, &vp, 0, &mut out);
            println!("{:>5} {:>9.2} {:>9.2} {:>9.2} {:>9.2} {:>14.3}", w, a, b, c, d, w as f64 / 8.0);
        }
    }

    println!("\n== 2. Frame of reference: decode then add a base, against adding in the same pass (64 Ki values, width 12) ==");
    let n = 1 << 16;
    let v: Vec<u32> = (0..n).map(|_| (rng.next_u64() as u32) & mask(12)).collect();
    let vp = vertical::pack(&v, 12);
    let mut out = Vec::with_capacity(n);
    let two = gvals(&cfg, n, || { vertical::unpack(&vp, 0, &mut out); for x in out.iter_mut() { *x = x.wrapping_add(1_000_000); } out.len() });
    let one = gvals(&cfg, n, || { vertical::unpack(&vp, 1_000_000, &mut out); out.len() });
    let hand = neon(&cfg, n, &vp, 1_000_000, &mut out);
    println!("two passes {two:.2}   one pass {one:.2}   one pass, NEON {hand:.2}  (billions of values per second)");
    println!("as GB/s of decoded output: two passes {:.1}   one pass {:.1}   one pass, NEON {:.1}", 4.0 * two, 4.0 * one, 4.0 * hand);

    println!("\n== 3. Delta decoding, 1 Mi values: billions of values per second ==");
    let n = 1 << 20;
    let vals: Vec<u32> = (0..n).map(|_| rng.next_u64() as u32).collect();
    let d1 = delta::encode(&vals, 1);
    let d8 = delta::encode(&vals, 8);
    let mut out = Vec::with_capacity(n);
    println!("{:<34} {:>8.2}", "stride 1 (one dependency chain)", gvals(&cfg, n, || { delta::decode(&d1, 1, &mut out); out.len() }));
    println!("{:<34} {:>8.2}", "stride 8, scalar loop", gvals(&cfg, n, || { delta::decode(&d8, 8, &mut out); out.len() }));
    println!("{:<34} {:>8.2}", "stride 8, eight chains per step", gvals(&cfg, n, || { delta::decode_stride8(&d8, &mut out); out.len() }));

    println!("\n== 4. `region = 'x'` on a dictionary column of 2 M strings, 64 distinct (6-bit codes): ms per scan ==");
    let words: Vec<Vec<u8>> = (0..64).map(|i| format!("customer-segment-{i:03}").into_bytes()).collect();
    let values: Vec<Vec<u8>> = (0..2_000_000).map(|_| words[rng.below(64) as usize].clone()).collect();
    let col = DictColumn::build(&values);
    let present = b"customer-segment-007";
    let absent = b"customer-segment-zzz";
    let ms = |f: &mut dyn FnMut() -> usize| summarize(&bench(&cfg, || f()).ns_per_iter).median / 1e6;
    println!("{:<30} {:>10.3}", "decode strings, compare", ms(&mut || col.count_eq_decoding(present)));
    println!("{:<30} {:>10.3}", "compare codes", ms(&mut || col.count_eq_codes(present)));
    println!("{:<30} {:>10.3}", "absent value: codes", ms(&mut || col.count_eq_codes(absent)));
    println!("(packed column: {} KiB; raw strings: {} KiB)", col.codes.len() * 4 / 1024, values.iter().map(|v| v.len()).sum::<usize>() / 1024);
}
