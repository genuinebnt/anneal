//! The two timed demos: a uniform random matrix (GFLOP/s per kernel) and a skewed one (load balance and padding). Each
//! asserts its result against the serial CSR SpMV.

use std::time::Instant;

use crate::Rng;
use crate::checks::generators::random_x;
use crate::coo::Coo;
use crate::csr::Csr;
use crate::parallel::{merge_path_search, row_split_max_work, spmv_merge, spmv_row_parallel};
use crate::sell::Sell;

fn gflops(nnz: usize, reps: usize, secs: f64) -> f64 {
    2.0 * nnz as f64 * reps as f64 / secs / 1e9
}

fn time_spmv(label: &str, nnz: usize, reps: usize, mut f: impl FnMut() -> Vec<i64>, want: &[i64]) {
    let t0 = Instant::now();
    let mut last = Vec::new();
    for _ in 0..reps {
        last = f();
    }
    let s = t0.elapsed().as_secs_f64();
    assert_eq!(last, want);
    println!(
        "  {label:<22} {:>8.2} ms/spmv  {:>6.2} GFLOP/s",
        s * 1e3 / reps as f64,
        gflops(nnz, reps, s)
    );
}

/// Returns the matrix's nnz and what SELL-8-256 stores for it.
pub fn demo_uniform(rng: &mut Rng) -> (usize, usize) {
    let n = 200_000;
    let ent: Vec<_> = (0..n * 10)
        .map(|_| (rng.below(n), rng.below(n), rng.val()))
        .collect();
    let a = Csr::from_coo(&Coo {
        nrows: n,
        ncols: n,
        ent,
    });
    let x = random_x(rng, n);
    let want = a.spmv(&x);
    println!(
        "\nuniform random matrix: {n} rows, {} nnz (~{:.0} MB of CSR)",
        a.nnz(),
        (a.nnz() * 16) as f64 / 1e6
    );
    let sell = Sell::from_csr(&a, 8, 256);
    time_spmv("CSR serial", a.nnz(), 10, || a.spmv(&x), &want);
    time_spmv(
        "CSR row-parallel T=4",
        a.nnz(),
        10,
        || spmv_row_parallel(&a, &x, 4),
        &want,
    );
    time_spmv(
        "merge-path T=4",
        a.nnz(),
        10,
        || spmv_merge(&a, &x, 4),
        &want,
    );
    time_spmv("SELL-8-256 serial", a.nnz(), 10, || sell.spmv(&x), &want);
    println!(
        "  SELL padding overhead: stored {} vs nnz {} ({:.2}x)",
        sell.stored(),
        a.nnz(),
        sell.stored() as f64 / a.nnz() as f64
    );
    (a.nnz(), sell.stored())
}

/// Returns the busiest thread's work under the equal-rows split and under merge-path, and what SELL-8-4096 stores.
pub fn demo_skewed(rng: &mut Rng) -> (usize, usize, usize) {
    // power-law-ish extreme: row 0 is completely dense, everything else has 2 entries
    let n = 50_000;
    let mut ent: Vec<(usize, usize, i64)> = (0..n).map(|c| (0, c, 1)).collect();
    for r in 1..n {
        ent.push((r, rng.below(n), rng.val()));
        ent.push((r, rng.below(n), rng.val()));
    }
    let a = Csr::from_coo(&Coo {
        nrows: n,
        ncols: n,
        ent,
    });
    let x = random_x(rng, n);
    let want = a.spmv(&x);
    let t = 4;
    let total = a.nrows + a.nnz();
    let merge_max = (0..t)
        .map(|k| {
            let lo = merge_path_search(&a.indptr, a.nrows, a.nnz(), k * total / t);
            let hi = merge_path_search(&a.indptr, a.nrows, a.nnz(), (k + 1) * total / t);
            (hi.0 - lo.0) + (hi.1 - lo.1)
        })
        .max()
        .unwrap();
    let row_max = row_split_max_work(&a, t);
    println!(
        "\nskewed matrix (one dense row): T={t}, ideal per-thread work {} items",
        total / t
    );
    println!(
        "  equal-rows split: busiest thread {row_max} items; merge-path: busiest {merge_max} items"
    );
    assert!(
        merge_max <= total.div_ceil(t),
        "merge path is perfectly balanced by construction"
    );
    assert!(
        row_max * 2 > merge_max * 3,
        "row split should be at least 1.5x worse on this matrix"
    );
    assert_eq!(spmv_merge(&a, &x, t), want);
    assert_eq!(spmv_row_parallel(&a, &x, t), want);

    let maxw = (0..n).map(|i| a.row_len(i)).max().unwrap();
    let ell_stored = n * maxw; // do not materialise: it would be 2.5e9 entries
    let sell = Sell::from_csr(&a, 8, 4096);
    assert_eq!(sell.spmv(&x), want);
    println!(
        "  storage: nnz {} | ELL would store {ell_stored} | SELL-8-4096 stores {}",
        a.nnz(),
        sell.stored()
    );
    assert!(
        sell.stored() * 100 < ell_stored,
        "chunk-local padding avoids the global-maximum blow-up"
    );
    (row_max, merge_max, sell.stored())
}
