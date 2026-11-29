//! Two formats built from CSR. CSC is the CSR of the transpose, so its SpMV scatters into y. ELL pads every row to the
//! longest one: regular and SIMD-friendly, wasteful when row lengths vary.

use crate::csr::Csr;

pub(crate) struct Csc {
    nrows: usize,
    ncols: usize,
    colptr: Vec<usize>,
    rowidx: Vec<usize>,
    data: Vec<i64>,
}

impl Csc {
    pub(crate) fn from_csr(a: &Csr) -> Csc {
        // CSC of A is literally CSR of A^T with the field names changed
        let t = a.transpose();
        Csc {
            nrows: a.nrows,
            ncols: a.ncols,
            colptr: t.indptr,
            rowidx: t.indices,
            data: t.data,
        }
    }
    /// Column oriented: each x[c] is read once and reused for the whole column (good for x), y is scattered.
    #[allow(clippy::needless_range_loop)] // the loop walks column (or row) numbers, as the format's formula does
    pub(crate) fn spmv(&self, x: &[i64]) -> Vec<i64> {
        let mut y = vec![0i64; self.nrows];
        for c in 0..self.ncols {
            let xc = x[c];
            for k in self.colptr[c]..self.colptr[c + 1] {
                y[self.rowidx[k]] += self.data[k] * xc;
            }
        }
        y
    }
}

// ---------------------------------------------------------------- ELL

pub(crate) struct Ell {
    nrows: usize,
    width: usize,
    cols: Vec<usize>, // row-major nrows*width, padding = (col 0, val 0)
    vals: Vec<i64>,
}

impl Ell {
    pub(crate) fn from_csr(a: &Csr) -> Ell {
        let width = (0..a.nrows).map(|i| a.row_len(i)).max().unwrap_or(0);
        let mut cols = vec![0usize; a.nrows * width];
        let mut vals = vec![0i64; a.nrows * width];
        for i in 0..a.nrows {
            for (k, p) in (a.indptr[i]..a.indptr[i + 1]).enumerate() {
                cols[i * width + k] = a.indices[p];
                vals[i * width + k] = a.data[p];
            }
        }
        Ell {
            nrows: a.nrows,
            width,
            cols,
            vals,
        }
    }
    pub(crate) fn spmv(&self, x: &[i64]) -> Vec<i64> {
        let mut y = vec![0i64; self.nrows];
        for (i, out) in y.iter_mut().enumerate() {
            // padding multiplies 0 by x[0]: wasted work but branch-free, which is the point of ELL
            for k in 0..self.width {
                *out += self.vals[i * self.width + k] * x[self.cols[i * self.width + k]];
            }
        }
        y
    }
}
