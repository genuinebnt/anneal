//! Random projections. The Walsh-Hadamard butterfly and its explicit matrix, the `Projection` trait and its three
//! constructions (dense Gaussian, sparse signs, SRHT), the Johnson-Lindenstrauss dimension bound, and the two
//! measurements the checks make: the worst pairwise distortion and the spread of the norm ratio.

use crate::Rng;
use crate::linalg::{Vecs, apply, dist2, norm2};

/// In-place orthonormal fast Walsh-Hadamard transform (Sylvester order). Length must be a power of two. O(n log n).
pub(crate) fn fwht(x: &mut [f64]) {
    let n = x.len();
    assert!(n.is_power_of_two());
    let mut h = 1;
    while h < n {
        for block in x.chunks_exact_mut(2 * h) {
            let (a, b) = block.split_at_mut(h);
            for (p, q) in a.iter_mut().zip(b) {
                (*p, *q) = (*p + *q, *p - *q);
            }
        }
        h *= 2;
    }
    let s = 1.0 / (n as f64).sqrt();
    x.iter_mut().for_each(|v| *v *= s);
}

/// Oracle: H[i][j] = (-1)^popcount(i & j) / sqrt(n).
pub(crate) fn hadamard_matrix(n: usize) -> Vecs {
    let s = 1.0 / (n as f64).sqrt();
    (0..n)
        .map(|i| {
            (0..n)
                .map(|j| if (i & j).count_ones() % 2 == 0 { s } else { -s })
                .collect()
        })
        .collect()
}

// ---------- random projections ----------
pub(crate) trait Projection {
    fn project(&self, x: &[f64]) -> Vec<f64>;
}
pub(crate) struct Dense(Vecs);
impl Dense {
    pub(crate) fn gaussian(k: usize, d: usize, rng: &mut Rng) -> Self {
        let s = 1.0 / (k as f64).sqrt();
        Dense(
            (0..k)
                .map(|_| (0..d).map(|_| rng.gauss() * s).collect())
                .collect(),
        )
    }
}

impl Projection for Dense {
    fn project(&self, x: &[f64]) -> Vec<f64> {
        apply(&self.0, x)
    }
}

/// Sparse sign matrix stored as per-row lists of (column, sign).
pub(crate) struct Sparse {
    rows: Vec<Vec<(u32, bool)>>,
    scale: f64,
}

impl Sparse {
    pub(crate) fn new(k: usize, d: usize, s: usize, rng: &mut Rng) -> Self {
        let rows = (0..k)
            .map(|_| {
                (0..d as u32)
                    .filter_map(|j| {
                        // of 2s equally likely outcomes, one is "+", one is "-", the rest are zero
                        match rng.below(2 * s) {
                            0 => Some((j, true)),
                            1 => Some((j, false)),
                            _ => None,
                        }
                    })
                    .collect()
            })
            .collect();
        Sparse {
            rows,
            scale: (s as f64 / k as f64).sqrt(),
        }
    }
    pub(crate) fn nonzeros(&self) -> usize {
        self.rows.iter().map(|r| r.len()).sum()
    }
}

impl Projection for Sparse {
    fn project(&self, x: &[f64]) -> Vec<f64> {
        self.rows
            .iter()
            .map(|r| {
                self.scale
                    * r.iter()
                        .map(|&(j, plus)| if plus { x[j as usize] } else { -x[j as usize] })
                        .sum::<f64>()
            })
            .collect()
    }
}
pub(crate) struct Srht {
    signs: Vec<f64>,
    pub(crate) picks: Vec<usize>,
}

impl Srht {
    pub(crate) fn new(k: usize, d: usize, rng: &mut Rng) -> Self {
        assert!(d.is_power_of_two() && k <= d);
        let signs = (0..d)
            .map(|_| if rng.next_u64() >> 63 == 0 { 1.0 } else { -1.0 })
            .collect();
        let mut all: Vec<usize> = (0..d).collect();
        for i in 0..k {
            all.swap(i, i + rng.below(d - i)); // sample without replacement
        }
        all.truncate(k);
        Srht { signs, picks: all }
    }
}

impl Projection for Srht {
    fn project(&self, x: &[f64]) -> Vec<f64> {
        let mut y: Vec<f64> = x.iter().zip(&self.signs).map(|(v, s)| v * s).collect();
        fwht(&mut y);
        let scale = (y.len() as f64 / self.picks.len() as f64).sqrt();
        self.picks.iter().map(|&i| y[i] * scale).collect()
    }
}

pub(crate) fn jl_dim(m: usize, eps: f64, delta: f64) -> usize {
    (4.0 * ((m * (m - 1)) as f64 / delta).ln() / (eps * eps - eps * eps * eps)).ceil() as usize
}

/// Worst | |P(a-b)|^2 / |a-b|^2 - 1 | over all pairs, for pre-computed difference vectors with their squared norms.
pub(crate) fn max_distortion(p: &dyn Projection, points: &[Vec<f64>]) -> f64 {
    // the map is linear, so project each point once and compare pair distances
    let proj: Vecs = points.iter().map(|x| p.project(x)).collect();
    let mut worst = 0.0f64;
    for i in 0..points.len() {
        for j in 0..i {
            worst =
                worst.max((dist2(&proj[i], &proj[j]) / dist2(&points[i], &points[j]) - 1.0).abs());
        }
    }
    worst
}
type Maker = Box<dyn Fn(usize, usize, &mut Rng) -> Box<dyn Projection>>;
pub(crate) fn constructions() -> Vec<(&'static str, bool, Maker)> {
    vec![
        (
            "gaussian",
            true,
            Box::new(|k, d, r: &mut Rng| Box::new(Dense::gaussian(k, d, r)) as Box<dyn Projection>),
        ),
        (
            "sparse s=3",
            true,
            Box::new(|k, d, r: &mut Rng| Box::new(Sparse::new(k, d, 3, r)) as Box<dyn Projection>),
        ),
        (
            "srht",
            false,
            Box::new(|k, d, r: &mut Rng| Box::new(Srht::new(k, d, r)) as Box<dyn Projection>),
        ),
    ]
}

/// Sample variance of |Px|^2/|x|^2 over fresh projections, and the mean.
pub(crate) fn ratio_stats(
    x: &[f64],
    trials: usize,
    rng: &mut Rng,
    make: &dyn Fn(&mut Rng) -> Box<dyn Projection>,
) -> (f64, f64) {
    let r: Vec<f64> = (0..trials)
        .map(|_| norm2(&make(rng).project(x)) / norm2(x))
        .collect();
    let mean = r.iter().sum::<f64>() / trials as f64;
    (
        mean,
        r.iter().map(|v| (v - mean).powi(2)).sum::<f64>() / (trials - 1) as f64,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fwht_of_a_one_hot_vector_spreads_it_evenly() {
        let mut x = vec![0.0; 16];
        x[5] = 1.0;
        fwht(&mut x);
        assert!(
            x.iter().all(|v| (v.abs() - 0.25).abs() < 1e-15),
            "every entry is +-1/sqrt(16)"
        );
    }

    #[test]
    fn the_jl_bound_grows_with_one_over_eps_squared_not_with_the_dimension() {
        let (coarse, fine) = (jl_dim(1000, 0.5, 0.05), jl_dim(1000, 0.25, 0.05));
        assert!(
            fine > 2 * coarse,
            "halving eps more than doubles k: {coarse} -> {fine}"
        );
        assert_eq!(jl_dim(24, 0.5, 0.05), 298);
    }

    #[test]
    fn every_projection_is_linear() {
        let mut rng = Rng::new(8);
        for (name, _, make) in constructions() {
            let p = make(16, 64, &mut rng);
            let (a, b) = (rng.gauss_vec(64), rng.gauss_vec(64));
            let sum: Vec<f64> = a.iter().zip(&b).map(|(x, y)| x + 2.0 * y).collect();
            let want: Vec<f64> = p
                .project(&a)
                .iter()
                .zip(p.project(&b))
                .map(|(x, y)| x + 2.0 * y)
                .collect();
            assert!(dist2(&p.project(&sum), &want) < 1e-18, "{name}");
        }
    }
}
