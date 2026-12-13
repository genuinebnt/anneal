//! The clause matrix: rows are arms, columns are the places still to inspect (occurrences). SPECIALISE keeps the rows
//! that fit one constructor or one integer segment; DEFAULT keeps the wildcard rows. Integer columns are cut into
//! segments at every range endpoint.

use std::collections::BTreeSet;

use crate::naive::expand;
use crate::types::{Arm, Guard, Pat, TyId, ctors};

// ---------------------------------------------------------------- the matrix

/// A path from the scrutinee: [] is the whole value, [1, 0] is argument 0 of argument 1.
pub(crate) type Occ = Vec<usize>;
#[derive(Clone)]
pub(crate) struct Row {
    pub(crate) pats: Vec<Pat>,
    pub(crate) binds: Vec<(usize, Occ)>,
    pub(crate) arm: usize,
    pub(crate) guard: Option<Guard>,
}
#[derive(Clone)]
pub(crate) struct Matrix {
    pub(crate) cols: Vec<(Occ, TyId)>,
    pub(crate) rows: Vec<Row>,
}
pub(crate) fn refutable(p: &Pat) -> bool {
    !matches!(p, Pat::Wild | Pat::Bind(_))
}
impl Matrix {
    pub(crate) fn new(ty: TyId, arms: &[Arm]) -> Matrix {
        let rows = arms
            .iter()
            .enumerate()
            .flat_map(|(i, a)| {
                expand(&a.pat).into_iter().map(move |p| Row {
                    pats: vec![p],
                    binds: vec![],
                    arm: i,
                    guard: a.guard,
                })
            })
            .collect();
        Matrix {
            cols: vec![(vec![], ty)],
            rows,
        }
    }
    /// Remove column `c` from a row, appending `new_pats` at the front; a variable in the removed cell becomes a binding of its occurrence.
    fn rewrite_row(&self, row: &Row, c: usize, new_pats: Vec<Pat>) -> Row {
        let mut r = row.clone();
        if let Pat::Bind(x) = r.pats.remove(c) {
            r.binds.push((x, self.cols[c].0.clone()));
        }
        r.pats.splice(0..0, new_pats);
        r
    }
    fn cols_with(&self, c: usize, new_cols: Vec<(Occ, TyId)>) -> Vec<(Occ, TyId)> {
        let mut cols = self.cols.clone();
        cols.remove(c);
        cols.splice(0..0, new_cols);
        cols
    }
    pub(crate) fn specialise_ctor(&self, c: usize, k: usize) -> Matrix {
        let (occ, ty) = &self.cols[c];
        let arg_tys = ctors(*ty)[k].1;
        let new_cols = arg_tys
            .iter()
            .enumerate()
            .map(|(i, t)| ([occ.clone(), vec![i]].concat(), *t))
            .collect();
        let rows = self
            .rows
            .iter()
            .filter_map(|r| match &r.pats[c] {
                Pat::Ctor(d, args) if *d == k => Some(self.rewrite_row(r, c, args.clone())),
                Pat::Wild | Pat::Bind(_) => {
                    Some(self.rewrite_row(r, c, vec![Pat::Wild; arg_tys.len()]))
                }
                _ => None,
            })
            .collect();
        Matrix {
            cols: self.cols_with(c, new_cols),
            rows,
        }
    }
    /// `seg` must be a segment from `segments`: every range in the column either contains it or misses it.
    pub(crate) fn specialise_int(&self, c: usize, seg: (i64, i64)) -> Matrix {
        let rows = self
            .rows
            .iter()
            .filter(|r| match &r.pats[c] {
                Pat::Range(lo, hi) => *lo <= seg.0 && seg.1 <= *hi,
                Pat::Wild | Pat::Bind(_) => true,
                other => panic!("constructor pattern in an integer column: {other:?}"),
            })
            .map(|r| self.rewrite_row(r, c, vec![]))
            .collect();
        Matrix {
            cols: self.cols_with(c, vec![]),
            rows,
        }
    }
    pub(crate) fn default_matrix(&self, c: usize) -> Matrix {
        let rows = self
            .rows
            .iter()
            .filter(|r| !refutable(&r.pats[c]))
            .map(|r| self.rewrite_row(r, c, vec![]))
            .collect();
        Matrix {
            cols: self.cols_with(c, vec![]),
            rows,
        }
    }
    pub(crate) fn head_ctors(&self, c: usize) -> BTreeSet<usize> {
        self.rows
            .iter()
            .filter_map(|r| {
                if let Pat::Ctor(k, _) = &r.pats[c] {
                    Some(*k)
                } else {
                    None
                }
            })
            .collect()
    }
    pub(crate) fn head_ranges(&self, c: usize) -> Vec<(i64, i64)> {
        self.rows
            .iter()
            .filter_map(|r| {
                if let Pat::Range(a, b) = &r.pats[c] {
                    Some((*a, *b))
                } else {
                    None
                }
            })
            .collect()
    }
}
/// Cut [lo, hi] at every endpoint of `ranges`: returns (segment, is it covered by some range?).
pub(crate) fn segments((lo, hi): (i64, i64), ranges: &[(i64, i64)]) -> Vec<((i64, i64), bool)> {
    let mut cuts = BTreeSet::from([lo, hi + 1]);
    for (a, b) in ranges {
        cuts.extend([*a, *b + 1].into_iter().filter(|x| *x > lo && *x <= hi));
    }
    let cuts: Vec<i64> = cuts.into_iter().collect();
    cuts.windows(2)
        .map(|w| {
            (
                (w[0], w[1] - 1),
                ranges.iter().any(|(a, b)| *a <= w[0] && w[1] - 1 <= *b),
            )
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::{OPT, RGB};

    #[test]
    fn segments_cut_the_domain_at_every_endpoint() {
        let got = segments((0, 9), &[(2, 4), (4, 6)]);
        assert_eq!(
            got,
            [
                ((0, 1), false),
                ((2, 3), true),
                ((4, 4), true),
                ((5, 6), true),
                ((7, 9), false)
            ]
        );
    }

    #[test]
    fn specialising_keeps_matching_and_wildcard_rows() {
        // match o { None => 0, Some(x) => 1, _ => 2 }: under Some, rows 1 and 2 stay, with one new column each.
        let arms = [
            Arm {
                pat: Pat::Ctor(0, vec![]),
                guard: None,
            },
            Arm {
                pat: Pat::Ctor(1, vec![Pat::Bind(1)]),
                guard: None,
            },
            Arm {
                pat: Pat::Wild,
                guard: None,
            },
        ];
        let m = Matrix::new(OPT, &arms);
        let s = m.specialise_ctor(0, 1);
        assert_eq!(s.rows.iter().map(|r| r.arm).collect::<Vec<_>>(), [1, 2]);
        assert_eq!(s.cols, [(vec![0], RGB)]);
        assert_eq!(m.default_matrix(0).rows.len(), 1);
    }
}
