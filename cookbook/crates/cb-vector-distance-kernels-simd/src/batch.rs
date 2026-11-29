//! Many values at once. One query against a whole matrix, row-major or in blocks of 8 rows stored dimension-major;
//! squared L2 that gives up early once it passes a bound; and three ways to sum a list of floats, whose answers
//! differ because float addition is not associative.

use crate::dispatch::Kernels;
use crate::portable::l2_chunked;

pub(crate) fn batch_dot_rowmajor(k: &Kernels, q: &[f32], mat: &[f32], dim: usize, out: &mut [f32]) {
    for (o, row) in out.iter_mut().zip(mat.chunks_exact(dim)) {
        *o = (k.dot)(q, row);
    }
}

/// Blocks of 8 rows stored dimension-major: block[d * 8 + j] = row j, dim d. Row j lives in SIMD lane j, so
/// 8 dot products need no horizontal sum at all. Padding rows (zeros) are ignored by the caller.
pub(crate) struct BlockedMat {
    dim: usize,
    rows: usize,
    data: Vec<f32>,
}

impl BlockedMat {
    pub(crate) fn from_rows(mat: &[f32], dim: usize) -> Self {
        let rows = mat.len() / dim;
        let blocks = rows.div_ceil(8);
        let mut data = vec![0.0f32; blocks * 8 * dim];
        for r in 0..rows {
            for d in 0..dim {
                data[(r / 8) * 8 * dim + d * 8 + r % 8] = mat[r * dim + d];
            }
        }
        BlockedMat { dim, rows, data }
    }
    pub(crate) fn dot_all(&self, q: &[f32], out: &mut [f32]) {
        for (b, blk) in self.data.chunks_exact(8 * self.dim).enumerate() {
            let mut acc = [0.0f32; 8];
            for (d, lane) in blk.chunks_exact(8).enumerate() {
                let qd = q[d]; // one broadcast, 8 FMAs worth of work
                for j in 0..8 {
                    acc[j] += qd * lane[j];
                }
            }
            for j in 0..8 {
                if b * 8 + j < self.rows {
                    out[b * 8 + j] = acc[j];
                }
            }
        }
    }
}

// ---------- early abandon ----------
/// Squared L2 that gives up once the partial sum exceeds `bound`. Returns the partial sum when abandoned
/// (always > bound and <= the true distance), or the exact distance when it finished (always <= bound is NOT implied
/// for the very last block, so callers compare with `<= bound` themselves).
pub(crate) fn l2_early_abandon(a: &[f32], b: &[f32], bound: f32) -> (f32, usize) {
    let mut acc = 0.0f32;
    let mut i = 0;
    let mut dims_read = 0;
    while i < a.len() {
        let end = (i + 16).min(a.len());
        acc += l2_chunked(&a[i..end], &b[i..end]);
        dims_read = end;
        if acc > bound {
            break;
        }
        i = end;
    }
    (acc, dims_read)
}

// ---------- summation accuracy ----------
pub(crate) fn sum_naive(x: &[f32]) -> f32 {
    x.iter().fold(0.0, |a, v| a + v)
}
pub(crate) fn sum_lanes(x: &[f32]) -> f32 {
    let mut l = [0.0f32; 16];
    let c = x.chunks_exact(16);
    let rem = c.remainder();
    for ch in c {
        for i in 0..16 {
            l[i] += ch[i];
        }
    }
    l.iter().sum::<f32>() + rem.iter().sum::<f32>()
}
pub(crate) fn sum_kahan(x: &[f32]) -> f32 {
    let (mut s, mut c) = (0.0f32, 0.0f32);
    for &v in x {
        let y = v - c;
        let t = s + y;
        c = (t - s) - y; // the low bits that were lost when adding y to s
        s = t;
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dispatch::best;

    #[test]
    fn the_blocked_layout_gives_the_row_major_answers_for_a_partial_last_block() {
        let (rows, dim) = (11, 3);
        let mat: Vec<f32> = (0..rows * dim).map(|i| (i % 5) as f32).collect();
        let q = [1.0, -1.0, 2.0];
        let mut row_out = vec![0.0; rows];
        batch_dot_rowmajor(best(), &q, &mat, dim, &mut row_out);
        let mut blk_out = vec![f32::NAN; rows];
        BlockedMat::from_rows(&mat, dim).dot_all(&q, &mut blk_out);
        assert_eq!(row_out, blk_out);
    }

    #[test]
    fn early_abandon_stops_after_the_first_block_that_passes_the_bound() {
        let (a, b) = (vec![1.0f32; 64], vec![0.0f32; 64]);
        assert_eq!(l2_early_abandon(&a, &b, 10.0), (16.0, 16));
        assert_eq!(l2_early_abandon(&a, &b, 100.0), (64.0, 64));
    }

    #[test]
    fn kahan_keeps_the_low_bits_a_plain_sum_loses() {
        let x = vec![0.1f32; 100_000];
        let exact = 0.1f32 as f64 * 1e5;
        let err = |s: f32| (s as f64 - exact).abs();
        assert!(err(sum_kahan(&x)) < err(sum_lanes(&x)));
        assert!(err(sum_lanes(&x)) < err(sum_naive(&x)));
    }
}
