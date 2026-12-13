//! The dense oracle every kernel is compared with, and COO: (row, col, value) triples, duplicates summed.

use crate::Rng;

pub(crate) type Dense = Vec<Vec<i64>>;

pub(crate) fn dense_mv(a: &Dense, x: &[i64]) -> Vec<i64> {
    a.iter()
        .map(|row| row.iter().zip(x).map(|(p, q)| p * q).sum())
        .collect()
}

pub(crate) fn dense_mm(a: &Dense, b: &Dense) -> Dense {
    let (n, k, m) = (a.len(), b.len(), b.first().map_or(0, |r| r.len()));
    let mut c = vec![vec![0i64; m]; n];
    for i in 0..n {
        for t in 0..k {
            for j in 0..m {
                c[i][j] += a[i][t] * b[t][j];
            }
        }
    }
    c
}

// ---------------------------------------------------------------- COO

#[derive(Clone, Debug)]
pub(crate) struct Coo {
    pub(crate) nrows: usize,
    pub(crate) ncols: usize,
    pub(crate) ent: Vec<(usize, usize, i64)>,
}

impl Coo {
    pub(crate) fn random(rng: &mut Rng, nrows: usize, ncols: usize, max_nnz: usize) -> Coo {
        let nnz = rng.below(max_nnz + 1);
        let ent = (0..nnz)
            .map(|_| (rng.below(nrows), rng.below(ncols), rng.val()))
            .collect();
        Coo { nrows, ncols, ent }
    }

    /// Duplicates are SUMMED (the convention used by scipy and most libraries).
    pub(crate) fn to_dense(&self) -> Dense {
        let mut d = vec![vec![0i64; self.ncols]; self.nrows];
        for &(r, c, v) in &self.ent {
            d[r][c] += v;
        }
        d
    }

    /// Scatter SpMV: no structure needed, but y is written at random places.
    pub(crate) fn spmv(&self, x: &[i64]) -> Vec<i64> {
        let mut y = vec![0i64; self.nrows];
        for &(r, c, v) in &self.ent {
            y[r] += v * x[c];
        }
        y
    }
}
