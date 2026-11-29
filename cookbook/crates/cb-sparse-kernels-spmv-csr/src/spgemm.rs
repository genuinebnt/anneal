//! SpGEMM, sparse matrix times sparse matrix, by Gustavson's row-by-row method.

use crate::csr::Csr;

/// C = A * B, row by row. For row i of A, every a_ik scales row k of B into a dense accumulator.
/// `mark[c] == i` tells whether column c was already touched for this row, so we never clear the whole accumulator.
pub(crate) fn spgemm(a: &Csr, b: &Csr) -> Csr {
    assert_eq!(a.ncols, b.nrows);
    let mut acc = vec![0i64; b.ncols];
    let mut mark = vec![usize::MAX; b.ncols];
    let (mut indptr, mut indices, mut data) = (vec![0usize], Vec::new(), Vec::new());
    for i in 0..a.nrows {
        let mut cols: Vec<usize> = Vec::new();
        for k in a.indptr[i]..a.indptr[i + 1] {
            let (j, av) = (a.indices[k], a.data[k]);
            for p in b.indptr[j]..b.indptr[j + 1] {
                let c = b.indices[p];
                if mark[c] != i {
                    mark[c] = i;
                    acc[c] = 0;
                    cols.push(c);
                }
                acc[c] += av * b.data[p];
            }
        }
        cols.sort_unstable(); // keep CSR rows sorted; hash-based SpGEMMs skip this or sort lazily
        for c in cols {
            indices.push(c);
            data.push(acc[c]);
        }
        indptr.push(indices.len());
    }
    Csr {
        nrows: a.nrows,
        ncols: b.ncols,
        indptr,
        indices,
        data,
    }
}
