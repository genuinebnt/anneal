//! SpTRSV, the sparse triangular solve L x = b: serial, and level-scheduled (the rows of one level are independent).

use std::thread;

use crate::csr::Csr;

fn solve_row(l: &Csr, b: &[i64], x: &[i64], i: usize) -> i64 {
    let (lo, hi) = (l.indptr[i], l.indptr[i + 1] - 1); // last entry is the unit diagonal
    let mut s = b[i];
    for k in lo..hi {
        s = s.wrapping_sub(l.data[k].wrapping_mul(x[l.indices[k]]));
    }
    s
}

pub(crate) fn sptrsv_serial(l: &Csr, b: &[i64]) -> Vec<i64> {
    let mut x = vec![0i64; l.nrows];
    for i in 0..l.nrows {
        x[i] = solve_row(l, b, &x, i);
    }
    x
}

/// level[i] = 1 + max level of the rows it depends on. All rows of one level are mutually independent.
pub(crate) fn level_sets(l: &Csr) -> Vec<Vec<usize>> {
    let mut level = vec![0usize; l.nrows];
    let mut levels: Vec<Vec<usize>> = Vec::new();
    for i in 0..l.nrows {
        let hi = l.indptr[i + 1] - 1;
        level[i] = l.indices[l.indptr[i]..hi]
            .iter()
            .map(|&j| level[j] + 1)
            .max()
            .unwrap_or(0);
        if level[i] == levels.len() {
            levels.push(Vec::new());
        }
        levels[level[i]].push(i);
    }
    levels
}

pub(crate) fn sptrsv_levels(l: &Csr, b: &[i64], levels: &[Vec<usize>], t: usize) -> Vec<i64> {
    let mut x = vec![0i64; l.nrows];
    for rows in levels {
        if t > 1 && rows.len() >= 256 {
            let per = rows.len().div_ceil(t);
            let xr = &x;
            let results: Vec<Vec<(usize, i64)>> = thread::scope(|s| {
                let hs: Vec<_> = rows
                    .chunks(per)
                    .map(|chunk| {
                        s.spawn(move || {
                            chunk
                                .iter()
                                .map(|&i| (i, solve_row(l, b, xr, i)))
                                .collect::<Vec<_>>()
                        })
                    })
                    .collect();
                hs.into_iter().map(|h| h.join().unwrap()).collect()
            });
            for (i, v) in results.into_iter().flatten() {
                x[i] = v;
            }
        } else {
            for &i in rows {
                x[i] = solve_row(l, b, &x, i);
            }
        }
    }
    x
}

pub(crate) fn lower_mul_wrapping(l: &Csr, x: &[i64]) -> Vec<i64> {
    (0..l.nrows)
        .map(|i| {
            (l.indptr[i]..l.indptr[i + 1]).fold(0i64, |s, k| {
                s.wrapping_add(l.data[k].wrapping_mul(x[l.indices[k]]))
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::coo::Coo;

    #[test]
    fn a_chain_has_one_row_per_level_and_independent_rows_share_one() {
        // rows 0 and 1 depend on nothing, row 2 on row 0, row 3 on row 2: three levels, the first one two rows wide
        let ent = vec![
            (0, 0, 1),
            (1, 1, 1),
            (2, 0, 2),
            (2, 2, 1),
            (3, 2, -1),
            (3, 3, 1),
        ];
        let l = Csr::from_coo(&Coo {
            nrows: 4,
            ncols: 4,
            ent,
        });
        let levels = level_sets(&l);
        assert_eq!(levels.len(), 3);
        assert_eq!(levels[0].len(), 2);
        let b = [1, 2, 3, 4];
        let x = sptrsv_serial(&l, &b);
        assert_eq!(x, [1, 2, 1, 5]);
        assert_eq!(sptrsv_levels(&l, &b, &levels, 2), x);
    }
}
