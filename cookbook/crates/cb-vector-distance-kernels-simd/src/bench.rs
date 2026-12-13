//! The printed benchmark: one query against 20,000 vectors of 768 dimensions, for every kernel and storage format.
//! Timings are printed, never asserted.

use std::hint::black_box;
use std::time::Instant;

use crate::Rng;
use crate::batch::BlockedMat;
use crate::dispatch::{hamming_variants, variants};
use crate::storage::{dot_f16, dot_i8, f32_to_f16, quantize_i8};

/// Runs the benchmark and prints its table.
pub fn bench() {
    let (dim, rows) = (768usize, 20_000usize);
    let mut rng = Rng(0xbe9c);
    let mat: Vec<f32> = (0..rows * dim).map(|_| rng.gauss()).collect();
    let q: Vec<f32> = (0..dim).map(|_| rng.gauss()).collect();
    let mut out = vec![0.0f32; rows];
    println!(
        "\nbench: 1 query vs {rows} x {dim}-dim f32 ({} MB, larger than L2 so this is bandwidth-bound)",
        rows * dim * 4 / (1 << 20)
    );
    println!("{:<22} {:>10} {:>10}", "kernel", "GFLOP/s", "GB/s");
    let report = |name: &str, secs: f64, reps: usize, flops_per: f64, bytes_per: f64| {
        let n = (rows * reps) as f64;
        println!(
            "{name:<22} {:>10.2} {:>10.2}",
            n * flops_per / secs / 1e9,
            n * bytes_per / secs / 1e9
        );
    };
    let reps = 20;
    for k in variants() {
        let t = Instant::now();
        for _ in 0..reps {
            for (o, row) in out.iter_mut().zip(mat.chunks_exact(dim)) {
                *o = (k.dot)(black_box(&q), row);
            }
            black_box(&out);
        }
        report(
            &format!("dot {}", k.name),
            t.elapsed().as_secs_f64(),
            reps,
            2.0 * dim as f64,
            4.0 * dim as f64,
        );
    }
    let blocked = BlockedMat::from_rows(&mat, dim);
    let t = Instant::now();
    for _ in 0..reps {
        blocked.dot_all(black_box(&q), &mut out);
        black_box(&out);
    }
    report(
        "dot blocked8 layout",
        t.elapsed().as_secs_f64(),
        reps,
        2.0 * dim as f64,
        4.0 * dim as f64,
    );
    let half: Vec<u16> = mat.iter().map(|x| f32_to_f16(*x)).collect();
    let qh: Vec<u16> = q.iter().map(|x| f32_to_f16(*x)).collect();
    let t = Instant::now();
    for _ in 0..reps {
        for (o, row) in out.iter_mut().zip(half.chunks_exact(dim)) {
            *o = dot_f16(black_box(&qh), row);
        }
        black_box(&out);
    }
    report(
        "dot f16 (widen)",
        t.elapsed().as_secs_f64(),
        reps,
        2.0 * dim as f64,
        2.0 * dim as f64,
    );
    let q8 = quantize_i8(&q).q;
    let m8: Vec<i8> = mat
        .iter()
        .map(|x| (x * 40.0).clamp(-127.0, 127.0) as i8)
        .collect();
    let t = Instant::now();
    let mut acc = 0i64;
    for _ in 0..reps {
        for row in m8.chunks_exact(dim) {
            acc += dot_i8(black_box(&q8), row) as i64;
        }
    }
    black_box(acc);
    report(
        "dot i8 (i32 acc)",
        t.elapsed().as_secs_f64(),
        reps,
        2.0 * dim as f64,
        dim as f64,
    );
    let codes: Vec<u8> = mat
        .iter()
        .map(|x| (*x > 0.0) as u8)
        .collect::<Vec<_>>()
        .chunks(8)
        .map(|c| c.iter().enumerate().fold(0u8, |a, (i, b)| a | (b << i)))
        .collect();
    let cb = dim / 8;
    for (name, f) in hamming_variants() {
        let t = Instant::now();
        let mut tot = 0u64;
        for _ in 0..reps {
            for row in codes.chunks_exact(cb) {
                tot += f(black_box(&codes[..cb]), row) as u64;
            }
        }
        black_box(tot);
        report(
            &format!("hamming {name} ({} bit)", dim),
            t.elapsed().as_secs_f64(),
            reps,
            dim as f64,
            cb as f64,
        );
    }
}
