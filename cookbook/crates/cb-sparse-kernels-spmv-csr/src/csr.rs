//! CSR, compressed sparse rows: row pointers, column indices and values. The default format, and the one every other
//! format here is built from.

use crate::coo::{Coo, Dense};

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Csr {
    pub(crate) nrows: usize,
    pub(crate) ncols: usize,
    pub(crate) indptr: Vec<usize>,
    pub(crate) indices: Vec<usize>,
    pub(crate) data: Vec<i64>,
}

impl Csr {
    pub(crate) fn from_coo(c: &Coo) -> Csr {
        let mut e = c.ent.clone();
        e.sort_by_key(|&(r, col, _)| (r, col));
        // merge duplicates: after sorting they are adjacent
        let mut merged: Vec<(usize, usize, i64)> = Vec::with_capacity(e.len());
        for (r, col, v) in e {
            if let Some(last) = merged.last_mut()
                && last.0 == r
                && last.1 == col
            {
                last.2 += v;
                continue;
            }
            merged.push((r, col, v));
        }
        let mut indptr = vec![0usize; c.nrows + 1];
        for &(r, _, _) in &merged {
            indptr[r + 1] += 1;
        }
        for i in 0..c.nrows {
            indptr[i + 1] += indptr[i];
        }
        Csr {
            nrows: c.nrows,
            ncols: c.ncols,
            indptr,
            indices: merged.iter().map(|t| t.1).collect(),
            data: merged.iter().map(|t| t.2).collect(),
        }
    }

    pub(crate) fn nnz(&self) -> usize {
        self.data.len()
    }
    pub(crate) fn row_len(&self, i: usize) -> usize {
        self.indptr[i + 1] - self.indptr[i]
    }

    #[allow(clippy::needless_range_loop)] // the loop walks row numbers, as the format's formula does
    pub(crate) fn to_dense(&self) -> Dense {
        let mut d = vec![vec![0i64; self.ncols]; self.nrows];
        for i in 0..self.nrows {
            for k in self.indptr[i]..self.indptr[i + 1] {
                d[i][self.indices[k]] += self.data[k];
            }
        }
        d
    }

    pub(crate) fn row_dot(&self, i: usize, x: &[i64]) -> i64 {
        let (lo, hi) = (self.indptr[i], self.indptr[i + 1]);
        self.indices[lo..hi]
            .iter()
            .zip(&self.data[lo..hi])
            .map(|(&c, &v)| v * x[c])
            .sum()
    }

    pub(crate) fn spmv(&self, x: &[i64]) -> Vec<i64> {
        (0..self.nrows).map(|i| self.row_dot(i, x)).collect()
    }

    /// Counting-sort transpose, O(nnz + ncols). Output rows come out sorted because we sweep source rows in order.
    pub(crate) fn transpose(&self) -> Csr {
        let mut ptr = vec![0usize; self.ncols + 1];
        for &c in &self.indices {
            ptr[c + 1] += 1;
        }
        for i in 0..self.ncols {
            ptr[i + 1] += ptr[i];
        }
        let mut next = ptr.clone();
        let mut idx = vec![0usize; self.nnz()];
        let mut dat = vec![0i64; self.nnz()];
        for r in 0..self.nrows {
            for k in self.indptr[r]..self.indptr[r + 1] {
                let c = self.indices[k];
                let p = next[c];
                next[c] += 1;
                idx[p] = r;
                dat[p] = self.data[k];
            }
        }
        Csr {
            nrows: self.ncols,
            ncols: self.nrows,
            indptr: ptr,
            indices: idx,
            data: dat,
        }
    }

    /// Half-bandwidth: max |row - col| over stored entries. Small bandwidth = x gathers stay near the diagonal = cache hits.
    pub(crate) fn bandwidth(&self) -> usize {
        let mut bw = 0;
        for i in 0..self.nrows {
            for k in self.indptr[i]..self.indptr[i + 1] {
                bw = bw.max(i.abs_diff(self.indices[k]));
            }
        }
        bw
    }

    /// Symmetric permutation: old index i becomes p[i], i.e. B = P A P^T.
    pub(crate) fn permute(&self, p: &[usize]) -> Csr {
        let mut ent = Vec::with_capacity(self.nnz());
        for i in 0..self.nrows {
            for k in self.indptr[i]..self.indptr[i + 1] {
                ent.push((p[i], p[self.indices[k]], self.data[k]));
            }
        }
        Csr::from_coo(&Coo {
            nrows: self.nrows,
            ncols: self.ncols,
            ent,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn csr(nrows: usize, ncols: usize, ent: Vec<(usize, usize, i64)>) -> Csr {
        Csr::from_coo(&Coo { nrows, ncols, ent })
    }

    #[test]
    fn duplicates_are_summed_and_rows_stay_sorted() {
        let a = csr(2, 3, vec![(1, 2, 5), (0, 1, 1), (1, 0, 2), (1, 2, -1)]);
        assert_eq!(a.indptr, [0, 1, 3]);
        assert_eq!(a.indices, [1, 0, 2]);
        assert_eq!(a.data, [1, 2, 4]);
        assert_eq!(a.spmv(&[1, 10, 100]), [10, 402]);
    }

    #[test]
    fn an_empty_row_has_equal_row_pointers() {
        let a = csr(3, 2, vec![(0, 0, 1), (2, 1, 1)]);
        assert_eq!(a.row_len(1), 0);
        assert_eq!(a.indptr[1], a.indptr[2]);
        assert_eq!(a.spmv(&[3, 4]), [3, 0, 4]);
    }

    #[test]
    fn bandwidth_is_the_farthest_entry_from_the_diagonal() {
        assert_eq!(
            csr(3, 3, vec![(0, 0, 1), (1, 1, 1), (2, 2, 1)]).bandwidth(),
            0
        );
        assert_eq!(csr(3, 3, vec![(0, 2, 1), (1, 1, 1)]).bandwidth(), 2);
    }
}
