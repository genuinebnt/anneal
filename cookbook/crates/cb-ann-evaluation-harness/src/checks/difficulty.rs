//! Dataset difficulty in three experiments: uniform data as the dimension grows, LID on embedded manifolds, and
//! queries that come from a different distribution than the data.

use crate::Rng;
use crate::checks::datasets::K;
use crate::data::{Hits, Mat, clusters, manifold, uniform};
use crate::difficulty::{difficulty, hubness};
use crate::harness::{evaluate, ground_truth};
use crate::index::IvfLite;

/// Returns (relative contrast, distance spread, hubness skew) for dimensions 2, 8, 32 and 128.
pub fn curse_of_dimensionality(rng: &mut Rng) -> Vec<(f64, f64, f64)> {
    println!(
        "\n=== uniform data, growing dimension (n=2000): distances concentrate and hubs appear ==="
    );
    println!(
        "  {:>5} {:>10} {:>16} {:>8} {:>10} {:>9} {:>9}",
        "dim", "rel.contr", "(dmax-dmin)/dmin", "LID", "N_10 skew", "max N_10", "N_10 = 0"
    );
    let mut rows = vec![];
    for dim in [2usize, 8, 32, 128] {
        let (data, q) = uniform(2100, dim, rng).split(2000);
        let (rc, spread, lid) = difficulty(&data, &q, 100);
        let (nk, skew) = hubness(&data, 10);
        assert_eq!(
            nk.iter().sum::<usize>(),
            10 * data.n,
            "every point names exactly 10 neighbours"
        );
        println!(
            "  {dim:>5} {rc:>10.2} {spread:>16.2} {lid:>8.1} {skew:>10.2} {:>9} {:>9}",
            nk.iter().max().unwrap(),
            nk.iter().filter(|&&c| c == 0).count()
        );
        rows.push((rc, spread, skew));
    }
    for w in rows.windows(2) {
        assert!(
            w[1].0 < w[0].0,
            "relative contrast should fall with dimension"
        );
        assert!(
            w[1].1 < w[0].1,
            "distance spread should fall with dimension"
        );
    }
    assert!(
        rows[3].2 > rows[0].2 + 1.0,
        "hubness skew should be far higher at 128 dims than at 2"
    );
    rows
}

/// Returns the LID estimates for latent dimensions 2, 8 and 32.
pub fn lid_sees_the_manifold(rng: &mut Rng) -> Vec<f64> {
    println!("\n=== LID measures the manifold, not the ambient dimension (n=4000, ambient 64) ===");
    let mut got = vec![];
    for latent in [2usize, 8, 32] {
        let (data, q) = manifold(4100, 64, latent, rng).split(4000);
        let (_, _, lid) = difficulty(&data, &q, 100);
        println!("  latent dimension {latent:>2} -> LID estimate {lid:.1}");
        got.push(lid);
    }
    assert!(
        (got[0] - 2.0).abs() < 0.5,
        "2-dim manifold estimate {}",
        got[0]
    );
    assert!(
        got[1] > 5.0 && got[1] < 9.0,
        "8-dim manifold estimate {}",
        got[1]
    );
    assert!(
        got[2] > got[1] + 5.0 && got[2] < 32.0,
        "the 32-dim estimate should be higher, and biased low"
    );
    got
}

/// Returns IVF recall for nprobe 1, 2, 4 and 8, each as [in-distribution, shifted a little, unseen clusters].
pub fn out_of_distribution(rng: &mut Rng) -> Vec<Vec<f64>> {
    // one generator call gives data and in-distribution queries with the same cluster centres
    let (data, inq) = clusters(6200, 24, 30, 2.0, 1.0, rng).split(6000);
    // two kinds of foreign query: a mild shift of the in-distribution queries, and a second call, which draws NEW cluster centres
    let dir: Vec<f32> = (0..24).map(|_| rng.gauss()).collect();
    let norm = dir.iter().map(|x| x * x).sum::<f32>().sqrt();
    let mild = Mat {
        n: inq.n,
        dim: inq.dim,
        v: inq
            .v
            .iter()
            .enumerate()
            .map(|(i, x)| x + 6.0 * dir[i % 24] / norm)
            .collect(),
    };
    let unseen = clusters(200, 24, 30, 2.0, 1.0, rng);
    let ivf = IvfLite::build(&data, 64, 8, rng);
    let sets = [&inq, &mild, &unseen];
    let truths: Vec<Vec<Hits>> = sets.iter().map(|q| ground_truth(&data, q, K)).collect();
    println!("\n=== out-of-distribution queries: same index, same nprobe ===");
    println!(
        "  {:>6} {:>10} {:>16} {:>16}",
        "nprobe", "in-dist", "shifted a little", "unseen clusters"
    );
    let mut rows = vec![];
    for p in [1usize, 2, 4, 8] {
        let r: Vec<f64> = (0..3)
            .map(|i| evaluate(&ivf, &data, sets[i], &truths[i], K, p).dist_recall)
            .collect();
        println!("  {p:>6} {:>10.3} {:>16.3} {:>16.3}", r[0], r[1], r[2]);
        // only at small nprobe: higher up, in-distribution recall sits at the ceiling and the gap closes
        if p <= 2 {
            assert!(
                r[0] - r[2] > 0.1,
                "queries from unseen clusters should lose recall at nprobe {p}: {:.3} vs {:.3}",
                r[0],
                r[2]
            );
        }
        rows.push(r);
    }
    println!(
        "  'foreign' is not automatically 'hard': the mild shift is printed because it can leave recall unchanged or even raise it."
    );
    rows
}
