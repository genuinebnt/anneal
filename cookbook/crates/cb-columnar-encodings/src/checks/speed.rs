//! Row layout against column layout, and scan speed on encoded data with zone maps. Timings are printed, never
//! asserted; the selection sizes and block counts are.

use std::hint::black_box;
use std::time::Instant;

use crate::checks::random::Rng;
use crate::segment::{Policy, ScanStats, Segment, plain_scan};

/// A 64-byte row. Only `c` is summed; the other columns are never read on purpose: they are the bytes a row store
/// must stream past to reach `c`.
#[derive(Clone, Copy)]
#[allow(dead_code)]
struct Row {
    id: i64,
    a: i64,
    b: i64,
    c: i64,
    d: i64,
    e: i64,
    f: i64,
    g: i64,
}

pub fn demo_layout() {
    const N: usize = 2_000_000;
    let rows: Vec<Row> = (0..N as i64)
        .map(|i| Row {
            id: i,
            a: i,
            b: i,
            c: i % 97,
            d: i,
            e: i,
            f: i,
            g: i,
        })
        .collect();
    let col_c: Vec<i64> = rows.iter().map(|r| r.c).collect();
    let t = Instant::now();
    let s_row: i64 = black_box(&rows).iter().map(|r| r.c).sum();
    let t_row = t.elapsed();
    let t = Instant::now();
    let s_col: i64 = black_box(&col_c).iter().sum();
    let t_col = t.elapsed();
    assert_eq!(s_row, s_col);
    println!(
        "layout: SUM(c) over {N} rows: row store streams {} MB in {:.2} ms, column streams {} MB in {:.2} ms",
        N * 64 / 1_000_000,
        t_row.as_secs_f64() * 1e3,
        N * 8 / 1_000_000,
        t_col.as_secs_f64() * 1e3
    );
}

fn time_scan(label: &str, col: &[Option<i64>], seg: &Segment, lo: i64, hi: i64) {
    let reps = 5;
    let t = Instant::now();
    let mut n_plain = 0;
    for _ in 0..reps {
        n_plain = black_box(plain_scan(black_box(col), lo, hi)).len();
    }
    let t_plain = t.elapsed().as_secs_f64() / reps as f64;
    let t = Instant::now();
    let mut stats = ScanStats::default();
    let mut n_enc = 0;
    for _ in 0..reps {
        let (sel, st) = seg.scan(black_box(lo), black_box(hi));
        n_enc = black_box(sel).len();
        stats = st;
    }
    let t_enc = t.elapsed().as_secs_f64() / reps as f64;
    assert_eq!(n_plain, n_enc);
    let rows = col.len() as f64;
    println!(
        "  {label:<26} sel={n_enc:>8} plain {:>7.1} Mrows/s | encoded {:>8.1} Mrows/s | blocks skip/whole/scan {}/{}/{}  {:.2} B/val",
        rows / t_plain / 1e6,
        rows / t_enc / 1e6,
        stats.skipped,
        stats.accepted_whole,
        stats.scanned,
        seg.bytes() as f64 / rows
    );
}

pub fn demo_scan_speed(rng: &mut Rng) {
    const N: usize = 2_000_000;
    println!("\nscan speed over {N} rows (timings are machine dependent and only printed):");
    let lowcard: Vec<Option<i64>> = (0..N).map(|_| Some(rng.below(100) as i64 * 7)).collect();
    let runs: Vec<Option<i64>> = (0..N).map(|i| Some((i / 700) as i64 % 50)).collect();
    let sorted: Vec<Option<i64>> = (0..N as i64).map(|i| Some(i * 3)).collect();
    let nulls: Vec<Option<i64>> = (0..N)
        .map(|_| (!rng.chance(20)).then(|| rng.below(5000) as i64))
        .collect();
    for (label, col, lo, hi) in [
        ("low-card, 5% selective", &lowcard, 0, 28),
        ("clustered runs (RLE)", &runs, 10, 14),
        ("sorted, narrow range", &sorted, 3_000_000, 3_003_000),
        ("20% nulls, 10% range", &nulls, 1000, 1499),
    ] {
        let seg = Segment::build(col, Policy::Auto);
        time_scan(label, col, &seg, lo, hi);
    }
    // Zone maps on random vs sorted data: a narrow predicate prunes everything on sorted data, nothing on random.
    let seg_sorted = Segment::build(&sorted, Policy::Auto);
    let (_, st) = seg_sorted.scan(3_000_000, 3_003_000);
    assert!(
        st.skipped as f64 > 0.99 * seg_sorted.blocks.len() as f64,
        "sorted data prunes nearly all blocks"
    );
    let seg_rand = Segment::build(&lowcard, Policy::Auto);
    let (_, st2) = seg_rand.scan(0, 28);
    assert_eq!(st2.skipped, 0, "unclustered data defeats zone maps");
    println!(
        "zone maps: sorted column skips {}/{} blocks, random column skips {}/{}",
        st.skipped,
        seg_sorted.blocks.len(),
        st2.skipped,
        seg_rand.blocks.len()
    );
}
