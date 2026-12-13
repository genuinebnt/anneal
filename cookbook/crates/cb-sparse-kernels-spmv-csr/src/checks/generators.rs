//! The random inputs the checks and demos need: vectors, unit lower-triangular matrices, permutations, banded matrices
//! and the path graph.

use crate::Rng;
use crate::coo::Coo;
use crate::csr::Csr;

pub(crate) fn random_x(rng: &mut Rng, n: usize) -> Vec<i64> {
    (0..n).map(|_| rng.val()).collect()
}

/// Random UNIT lower-triangular matrix: diagonal 1 (stored last in each row), a few entries strictly left of it.
pub(crate) fn random_unit_lower(rng: &mut Rng, n: usize, per_row: usize) -> Csr {
    let mut ent = Vec::new();
    for i in 0..n {
        ent.push((i, i, 1));
        if i > 0 {
            for _ in 0..rng.below(per_row + 1) {
                ent.push((i, rng.below(i), rng.val()));
            }
        }
    }
    Csr::from_coo(&Coo {
        nrows: n,
        ncols: n,
        ent,
    })
}

pub(crate) fn random_perm(rng: &mut Rng, n: usize) -> Vec<usize> {
    let mut p: Vec<usize> = (0..n).collect();
    for i in (1..n).rev() {
        p.swap(i, rng.below(i + 1));
    }
    p
}

/// Symmetric random banded matrix with half-bandwidth `b`.
pub(crate) fn banded(rng: &mut Rng, n: usize, b: usize) -> Csr {
    let mut ent = Vec::new();
    for i in 0..n {
        ent.push((i, i, 1));
        for j in i + 1..(i + b + 1).min(n) {
            if rng.below(2) == 0 {
                let v = rng.val();
                ent.push((i, j, v));
                ent.push((j, i, v));
            }
        }
    }
    Csr::from_coo(&Coo {
        nrows: n,
        ncols: n,
        ent,
    })
}

pub(crate) fn banded_path(n: usize) -> Csr {
    let mut ent = Vec::new();
    for i in 0..n {
        ent.push((i, i, 1));
        if i + 1 < n {
            ent.push((i, i + 1, 1));
            ent.push((i + 1, i, 1));
        }
    }
    Csr::from_coo(&Coo {
        nrows: n,
        ncols: n,
        ent,
    })
}
