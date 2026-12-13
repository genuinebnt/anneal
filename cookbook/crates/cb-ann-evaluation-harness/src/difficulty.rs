//! Dataset difficulty: relative contrast, the spread of distances, local intrinsic dimensionality (LID), and hubness.
//! These numbers explain why one benchmark result does not transfer to another dataset.

use crate::data::{Mat, exact_topk, l2};

/// (relative contrast, (d_max - d_min)/d_min, MLE local intrinsic dimensionality), each averaged over the queries.
pub(crate) fn difficulty(data: &Mat, queries: &Mat, k_lid: usize) -> (f64, f64, f64) {
    let (mut rc, mut spread, mut lid) = (0.0, 0.0, 0.0);
    for i in 0..queries.n {
        let mut d: Vec<f64> = (0..data.n)
            .map(|j| (l2(queries.row(i), data.row(j)) as f64).sqrt())
            .collect();
        d.sort_by(f64::total_cmp);
        let min = d[0].max(1e-12);
        rc += d.iter().sum::<f64>() / d.len() as f64 / min;
        spread += (d[d.len() - 1] - min) / min;
        lid += lid_mle(&d[..k_lid]);
    }
    let n = queries.n as f64;
    (rc / n, spread / n, lid / n)
}

/// Maximum-likelihood LID from sorted neighbour distances r_1..r_k. Zero distances are clamped.
pub(crate) fn lid_mle(r: &[f64]) -> f64 {
    let rk = r[r.len() - 1].max(1e-12);
    let mean: f64 = r.iter().map(|x| (x.max(1e-12) / rk).ln()).sum::<f64>() / r.len() as f64;
    if mean == 0.0 {
        f64::INFINITY
    } else {
        -1.0 / mean
    }
}

/// k-occurrence counts N_k over the whole set (each point's k nearest OTHER points), and the skewness of that distribution.
pub(crate) fn hubness(data: &Mat, k: usize) -> (Vec<usize>, f64) {
    let mut nk = vec![0usize; data.n];
    for i in 0..data.n {
        for (_, j) in exact_topk(data.row(i), data, k + 1)
            .into_iter()
            .filter(|h| h.1 as usize != i)
            .take(k)
        {
            nk[j as usize] += 1;
        }
    }
    let mean = nk.iter().sum::<usize>() as f64 / data.n as f64;
    let m2 = nk.iter().map(|&c| (c as f64 - mean).powi(2)).sum::<f64>() / data.n as f64;
    let m3 = nk.iter().map(|&c| (c as f64 - mean).powi(3)).sum::<f64>() / data.n as f64;
    (nk, m3 / m2.powf(1.5))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Rng;
    use crate::data::uniform;

    #[test]
    fn every_point_names_exactly_k_neighbours() {
        let data = uniform(150, 4, &mut Rng::new(2));
        let (nk, _) = hubness(&data, 5);
        assert_eq!(nk.iter().sum::<usize>(), 5 * 150);
    }

    #[test]
    fn lid_of_a_line_is_one() {
        // radii that grow linearly with the count: a 1-dim neighbourhood
        let r: Vec<f64> = (1..=1000).map(|i| i as f64).collect();
        assert!((lid_mle(&r) - 1.0).abs() < 0.02);
    }
}
