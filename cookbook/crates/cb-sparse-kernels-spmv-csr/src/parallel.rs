//! Parallel SpMV: equal rows per thread, and merge-path, which splits rows and non-zeros together into equal diagonals
//! so one dense row cannot starve a thread.

use std::thread;

use crate::csr::Csr;

/// Row-parallel: equal ROW counts per thread. Writes never conflict because y is split into disjoint slices.
pub(crate) fn spmv_row_parallel(a: &Csr, x: &[i64], t: usize) -> Vec<i64> {
    let mut y = vec![0i64; a.nrows];
    let per = a.nrows.div_ceil(t).max(1);
    thread::scope(|s| {
        for (ci, chunk) in y.chunks_mut(per).enumerate() {
            s.spawn(move || {
                for (k, out) in chunk.iter_mut().enumerate() {
                    *out = a.row_dot(ci * per + k, x);
                }
            });
        }
    });
    y
}

/// Find where diagonal d crosses the merge of A = row_end_offsets (indptr[1..]) and B = 0..nnz (non-zero indices).
/// Returns (rows consumed, non-zeros consumed) with rows + nz == d.  Binary search: O(log(rows)).
pub(crate) fn merge_path_search(
    indptr: &[usize],
    nrows: usize,
    nnz: usize,
    d: usize,
) -> (usize, usize) {
    let (mut lo, mut hi) = (d.saturating_sub(nnz), d.min(nrows));
    while lo < hi {
        let mid = (lo + hi) / 2;
        // row `mid` ends at indptr[mid+1]; it is consumed before non-zero (d-mid-1) iff it ends at or before it
        #[allow(clippy::int_plus_one)]
        // written as the comment above reads: ends at or before non-zero d-mid-1
        if indptr[mid + 1] <= d - mid - 1 {
            lo = mid + 1;
        } else {
            hi = mid;
        }
    }
    (lo, d - lo)
}

/// Merge-path SpMV: every thread gets exactly ceil((nrows+nnz)/T) "items" regardless of row-length skew.
/// Threads return (row, partial_sum) pairs; rows split across thread boundaries are fixed up by adding partials.
/// (Production kernels write complete rows directly and only carry the two boundary rows out; adding everything
/// is the same arithmetic and keeps this version short.)
pub(crate) fn spmv_merge(a: &Csr, x: &[i64], t: usize) -> Vec<i64> {
    let total = a.nrows + a.nnz();
    let coords: Vec<(usize, usize)> = (0..=t)
        .map(|k| merge_path_search(&a.indptr, a.nrows, a.nnz(), k * total / t))
        .collect();
    let parts: Vec<Vec<(usize, i64)>> = thread::scope(|s| {
        let handles: Vec<_> = (0..t)
            .map(|k| {
                let (start, end) = (coords[k], coords[k + 1]);
                s.spawn(move || {
                    let mut out = Vec::new();
                    let (mut i, mut j) = start;
                    while i < end.0 {
                        let mut sum = 0;
                        while j < a.indptr[i + 1] {
                            sum += a.data[j] * x[a.indices[j]];
                            j += 1;
                        }
                        out.push((i, sum));
                        i += 1;
                    }
                    // trailing partial row: its remaining non-zeros belong to the next thread
                    let mut sum = 0;
                    while j < end.1 {
                        sum += a.data[j] * x[a.indices[j]];
                        j += 1;
                    }
                    if i < a.nrows {
                        out.push((i, sum));
                    }
                    out
                })
            })
            .collect();
        handles.into_iter().map(|h| h.join().unwrap()).collect()
    });
    let mut y = vec![0i64; a.nrows];
    for (i, v) in parts.into_iter().flatten() {
        y[i] += v;
    }
    y
}

/// Max (rows + nnz) any thread processes under the naive equal-rows split.
pub(crate) fn row_split_max_work(a: &Csr, t: usize) -> usize {
    let per = a.nrows.div_ceil(t).max(1);
    (0..a.nrows)
        .step_by(per)
        .map(|lo| {
            let hi = (lo + per).min(a.nrows);
            (hi - lo) + (a.indptr[hi] - a.indptr[lo])
        })
        .max()
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::coo::Coo;

    #[test]
    fn merge_path_splits_one_dense_row_across_threads() {
        // one row with 100 entries and three empty rows: equal rows give one thread all the work
        let ent: Vec<_> = (0..100).map(|c| (0, c, 1)).collect();
        let a = Csr::from_coo(&Coo {
            nrows: 4,
            ncols: 100,
            ent,
        });
        let x = vec![1i64; 100];
        assert_eq!(spmv_merge(&a, &x, 4), [100, 0, 0, 0]);
        assert_eq!(row_split_max_work(&a, 4), 101);
        let total = a.nrows + a.nnz();
        let (i, j) = merge_path_search(&a.indptr, a.nrows, a.nnz(), total / 2);
        assert_eq!(i + j, total / 2);
        assert_eq!(
            i, 0,
            "half way along the path the dense row is still being consumed"
        );
    }
}
