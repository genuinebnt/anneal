//! The checks: every format and kernel against the dense oracle, the merge-path partition, SpTRSV and RCM. The binary
//! and the tests both run them, and a failed check panics with the old message.

use std::time::Instant;

use crate::Rng;
use crate::checks::generators::{banded, banded_path, random_perm, random_unit_lower, random_x};
use crate::coo::{Coo, dense_mm, dense_mv};
use crate::csc_ell::{Csc, Ell};
use crate::csr::Csr;
use crate::parallel::{merge_path_search, spmv_merge, spmv_row_parallel};
use crate::rcm::rcm;
use crate::sell::Sell;
use crate::spgemm::spgemm;
use crate::sptrsv::{level_sets, lower_mul_wrapping, sptrsv_levels, sptrsv_serial};

mod demos; // the timed uniform and skewed matrices
mod generators; // random vectors, matrices and permutations

pub use demos::{demo_skewed, demo_uniform};

pub fn test_formats_against_dense(rng: &mut Rng) {
    let mut seen_empty_row = false;
    let mut seen_dup = false;
    for _ in 0..1000 {
        let (nr, nc) = (1 + rng.below(12), 1 + rng.below(12));
        let coo = Coo::random(rng, nr, nc, 40);
        let dense = coo.to_dense();
        let x = random_x(rng, nc);
        let want = dense_mv(&dense, &x);

        let csr = Csr::from_coo(&coo);
        assert_eq!(
            csr.to_dense(),
            dense,
            "CSR round trip (duplicates must be summed)"
        );
        assert_eq!(
            csr.transpose().transpose(),
            csr,
            "transpose is an involution"
        );
        seen_empty_row |= (0..nr).any(|i| csr.row_len(i) == 0);
        seen_dup |= csr.nnz() < coo.ent.len();

        assert_eq!(coo.spmv(&x), want, "COO");
        assert_eq!(csr.spmv(&x), want, "CSR");
        assert_eq!(Csc::from_csr(&csr).spmv(&x), want, "CSC");
        assert_eq!(Ell::from_csr(&csr).spmv(&x), want, "ELL");
        for (c, sigma) in [(1, 1), (2, 1), (4, 8), (3, 7), (8, 64)] {
            assert_eq!(
                Sell::from_csr(&csr, c, sigma).spmv(&x),
                want,
                "SELL C={c} sigma={sigma}"
            );
        }
        for t in 1..=5 {
            assert_eq!(spmv_row_parallel(&csr, &x, t), want, "row-parallel T={t}");
            assert_eq!(spmv_merge(&csr, &x, t), want, "merge-path T={t}");
        }
        // SpGEMM against dense matrix product
        let m = 1 + rng.below(12);
        let b_coo = Coo::random(rng, nc, m, 40);
        let b = Csr::from_coo(&b_coo);
        assert_eq!(
            spgemm(&csr, &b).to_dense(),
            dense_mm(&dense, &b_coo.to_dense()),
            "SpGEMM"
        );
    }
    assert!(
        seen_empty_row && seen_dup,
        "the generator must exercise empty rows and COO duplicates"
    );
    println!(
        "1000 random matrices: COO/CSR/CSC/ELL/SELL/row-parallel/merge-path/SpGEMM all equal the dense oracle"
    );
}

pub fn test_merge_path_partition(rng: &mut Rng) {
    for _ in 0..500 {
        let n = 1 + rng.below(30);
        let csr = Csr::from_coo(&Coo::random(rng, n, n, 60));
        let total = csr.nrows + csr.nnz();
        let mut prev = (0, 0);
        for d in 0..=total {
            let (i, j) = merge_path_search(&csr.indptr, csr.nrows, csr.nnz(), d);
            assert_eq!(i + j, d);
            assert!(i >= prev.0 && j >= prev.1, "the path is monotone");
            // consumed rows must have ended at or before consumed non-zeros, unconsumed rows must end after
            if i > 0 {
                assert!(csr.indptr[i] <= j);
            }
            if i < csr.nrows && j > 0 {
                assert!(csr.indptr[i + 1] > j - 1);
            }
            prev = (i, j);
        }
    }
    println!("merge-path diagonals: monotone, consistent with row ends on 500 random matrices");
}

/// Returns the number of levels of the big matrix and the width of its widest level.
pub fn test_sptrsv(rng: &mut Rng) -> (usize, usize) {
    for _ in 0..300 {
        let n = 1 + rng.below(16);
        let l = random_unit_lower(rng, n, 3);
        let b = random_x(rng, n);
        let x = sptrsv_serial(&l, &b);
        assert_eq!(lower_mul_wrapping(&l, &x), b, "L x == b");
        let levels = level_sets(&l);
        assert_eq!(levels.iter().map(|v| v.len()).sum::<usize>(), n);
        assert_eq!(
            sptrsv_levels(&l, &b, &levels, 4),
            x,
            "level scheduled == serial"
        );
    }
    // big enough to take the threaded path (levels with >= 256 rows)
    let n = 20_000;
    let l = random_unit_lower(rng, n, 3);
    let b = random_x(rng, n);
    let levels = level_sets(&l);
    let t0 = Instant::now();
    let xs = sptrsv_serial(&l, &b);
    let ser = t0.elapsed();
    let t0 = Instant::now();
    let xp = sptrsv_levels(&l, &b, &levels, 4);
    let par = t0.elapsed();
    assert_eq!(xs, xp);
    assert_eq!(lower_mul_wrapping(&l, &xp), b);
    let widest = levels.iter().map(|v| v.len()).max().unwrap();
    println!(
        "SpTRSV n={n}: {} levels (parallelism = rows/levels = {:.0}), widest {widest}; serial {ser:?}, level-parallel {par:?}",
        levels.len(),
        n as f64 / levels.len() as f64
    );
    assert!(
        levels.len() < n / 10,
        "random DAGs are shallow: that is why level scheduling pays"
    );
    (levels.len(), widest)
}

/// Returns the total bandwidth of the banded matrices: original, scrambled, and after RCM.
pub fn test_rcm(rng: &mut Rng) -> (usize, usize, usize) {
    // a path graph scrambled: RCM must recover bandwidth 1 exactly
    for _ in 0..50 {
        let n = 2 + rng.below(60);
        let path = banded_path(n);
        let p = random_perm(rng, n);
        let scrambled = path.permute(&p);
        let q = rcm(&scrambled);
        let fixed = scrambled.permute(&q);
        assert_eq!(fixed.bandwidth(), 1, "RCM recovers a path");
    }
    // random banded matrices: RCM should crush the scrambled bandwidth
    let (mut sum_scr, mut sum_rcm, mut sum_orig) = (0, 0, 0);
    for _ in 0..100 {
        let n = 40 + rng.below(60);
        let a = banded(rng, n, 4);
        let scrambled = a.permute(&random_perm(rng, n));
        let q = rcm(&scrambled);
        let r = scrambled.permute(&q);
        sum_orig += a.bandwidth();
        sum_scr += scrambled.bandwidth();
        sum_rcm += r.bandwidth();
        // reordering must not change the mathematics: (P A P^T)(P x) == P (A x)
        let x = random_x(rng, n);
        let mut px = vec![0; n];
        for i in 0..n {
            px[q[i]] = x[i];
        }
        let y = scrambled.spmv(&x);
        let yr = r.spmv(&px);
        for i in 0..n {
            assert_eq!(yr[q[i]], y[i]);
        }
    }
    println!(
        "RCM on 100 scrambled banded matrices: total bandwidth original {sum_orig}, scrambled {sum_scr}, after RCM {sum_rcm}"
    );
    assert!(
        sum_rcm * 3 < sum_scr,
        "RCM must remove most of the scrambling"
    );
    (sum_orig, sum_scr, sum_rcm)
}
