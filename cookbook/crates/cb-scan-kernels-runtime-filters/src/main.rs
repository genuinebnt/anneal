use scan_kernels_runtime_filters::kernels::*;
use scan_kernels_runtime_filters::rtfilter::*;
use std::hint::black_box;
use std::time::Instant;

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
}

/// Best of several runs, in nanoseconds per element.
fn time(n: usize, mut f: impl FnMut()) -> f64 {
    let mut best = f64::MAX;
    for _ in 0..7 {
        let t = Instant::now();
        f();
        best = best.min(t.elapsed().as_nanos() as f64 / n as f64);
    }
    best
}

fn main() {
    println!("== 1. filter kernels: ns per row, 1M random i32 (4 MB, fits in cache); AVX2 on this CPU: {}", avx2_available());
    let mut rng = Rng(42);
    let n = 1 << 20;
    let col: Vec<i32> = (0..n).map(|_| (rng.next() % 100) as i32).collect();
    let mut out = Vec::new();
    println!("   {:>11}  {:>8} {:>10} {:>8} {:>8}", "selectivity", "branchy", "branchless", "avx2", "sum-fused");
    for pct in [1, 10, 50, 90, 99] {
        let c = pct;
        let a = time(n, || {
            branchy(black_box(&col), c, &mut out);
            black_box(&out);
        });
        let b = time(n, || {
            branchless(black_box(&col), c, &mut out);
            black_box(&out);
        });
        let v = time(n, || {
            avx2(black_box(&col), c, &mut out);
            black_box(&out);
        });
        let s = time(n, || {
            black_box(sum_where_lt(black_box(&col), c));
        });
        println!("   {:>10}%  {a:>8.2} {b:>10.2} {v:>8.2} {s:>8.2}", pct);
        let mut want = vec![];
        branchy(&col, c, &mut want);
        avx2(&col, c, &mut out);
        assert_eq!(out, want);
    }

    println!("== 2. runtime filters: a 500-key dimension joined with a 4M-row fact column sorted by key");
    let build: Vec<i32> = (0..500).map(|_| 400_000 + (rng.next() % 20_000) as i32).collect();
    let mut probe: Vec<i32> = (0..4_000_000).map(|_| (rng.next() % 2_000_000) as i32).collect();
    probe.sort();
    println!("   {:<22} {:>9} {:>11} {:>12} {:>12} {:>9}", "filter", "blocks", "rows read", "bloom said no", "hash probes", "matches");
    let mut first = None;
    for (name, mode) in [("none", Mode::None), ("min/max (zone map)", Mode::MinMax), ("min/max + Bloom", Mode::MinMaxBloom)] {
        let t = Instant::now();
        let s = join_count(&build, &probe, mode, 12);
        let ms = t.elapsed().as_secs_f64() * 1000.0;
        println!("   {name:<22} {:>9} {:>11} {:>12} {:>12} {:>9}   {ms:.1} ms", format!("{} skipped", s.blocks_skipped), s.rows_read, s.bloom_rejected, s.hash_probes, s.matches);
        assert_eq!(*first.get_or_insert(s.matches), s.matches, "a filter must never change the result");
    }
    println!("all assertions passed");
}
