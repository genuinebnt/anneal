//! SELL-C-sigma: sort rows by length inside windows of sigma, cut them into chunks of C rows, and pad each chunk only to
//! its own longest row. Inside a chunk the values are stored column-major, so C rows advance in lock-step.

use crate::csr::Csr;

pub(crate) struct Sell {
    nrows: usize,
    c: usize,
    perm: Vec<usize>, // sorted position -> original row (usize::MAX for padding rows)
    chunk_ptr: Vec<usize>,
    chunk_w: Vec<usize>,
    cols: Vec<usize>,
    vals: Vec<i64>,
}

impl Sell {
    pub(crate) fn from_csr(a: &Csr, c: usize, sigma: usize) -> Sell {
        let n = a.nrows;
        let padded = n.div_ceil(c) * c;
        let mut perm: Vec<usize> = (0..padded)
            .map(|i| if i < n { i } else { usize::MAX })
            .collect();
        // sort by descending length inside each window of sigma rows: neighbours get similar lengths,
        // but rows never move more than sigma places, which keeps the permutation of y cache-friendly
        for w in perm.chunks_mut(sigma.max(c)) {
            w.sort_by_key(|&r| std::cmp::Reverse(if r == usize::MAX { 0 } else { a.row_len(r) }));
        }
        let mut chunk_ptr = vec![0usize];
        let mut chunk_w = Vec::new();
        let (mut cols, mut vals) = (Vec::new(), Vec::new());
        for ch in 0..padded / c {
            let rows = &perm[ch * c..(ch + 1) * c];
            let w = rows
                .iter()
                .map(|&r| if r == usize::MAX { 0 } else { a.row_len(r) })
                .max()
                .unwrap();
            for k in 0..w {
                for &r in rows {
                    // column-major inside the chunk: element k of all C rows is contiguous (one SIMD load)
                    if r != usize::MAX && k < a.row_len(r) {
                        cols.push(a.indices[a.indptr[r] + k]);
                        vals.push(a.data[a.indptr[r] + k]);
                    } else {
                        cols.push(0);
                        vals.push(0);
                    }
                }
            }
            chunk_w.push(w);
            chunk_ptr.push(vals.len());
        }
        Sell {
            nrows: n,
            c,
            perm,
            chunk_ptr,
            chunk_w,
            cols,
            vals,
        }
    }

    pub(crate) fn stored(&self) -> usize {
        self.vals.len()
    }

    #[allow(clippy::needless_range_loop)] // the loop walks the rows of a chunk by number, as the format's formula does
    pub(crate) fn spmv(&self, x: &[i64]) -> Vec<i64> {
        let mut y = vec![0i64; self.nrows];
        let c = self.c;
        let mut acc = vec![0i64; c];
        for ch in 0..self.chunk_w.len() {
            acc.iter_mut().for_each(|a| *a = 0);
            let base = self.chunk_ptr[ch];
            for k in 0..self.chunk_w[ch] {
                for r in 0..c {
                    let p = base + k * c + r;
                    acc[r] += self.vals[p] * x[self.cols[p]];
                }
            }
            for r in 0..c {
                let orig = self.perm[ch * c + r];
                if orig != usize::MAX {
                    y[orig] = acc[r];
                }
            }
        }
        y
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::coo::Coo;

    #[test]
    fn each_chunk_pads_only_to_its_own_longest_row() {
        // row 0 has 4 entries, rows 1..8 have 1: chunks of C = 4 rows pad 4 + 1 entries wide, not 4 + 4
        let mut ent = vec![(0, 0, 1), (0, 1, 1), (0, 2, 1), (0, 3, 1)];
        ent.extend((1..8).map(|r| (r, r, 1)));
        let a = Csr::from_coo(&Coo {
            nrows: 8,
            ncols: 8,
            ent,
        });
        let sell = Sell::from_csr(&a, 4, 1);
        assert_eq!(
            sell.stored(),
            4 * 4 + 4,
            "chunk 0: 4 rows x 4 wide; chunk 1: 4 rows x 1 wide"
        );
        let x: Vec<i64> = (1..=8).collect();
        assert_eq!(sell.spmv(&x), a.spmv(&x));
    }
}
