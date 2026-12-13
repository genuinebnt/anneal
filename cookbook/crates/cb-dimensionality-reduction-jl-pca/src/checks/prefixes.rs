//! Matryoshka-style prefixes: recall from the first d' coordinates, a shortlist with rerank, and an exact scan that
//! stops early on the L2 lower bound.

use crate::Rng;
use crate::linalg::{Vecs, apply_all, dist2, mean_recall, random_orthonormal, recall, topk};
use crate::pca::Pca;

/// Prefix recall in the PCA basis and in a random one, and the exact early-abandon scan. Returns the percentage of
/// coordinates the scan read in the PCA basis and in the random basis.
pub(crate) fn part_prefixes(
    pca: &Pca,
    data: &[Vec<f64>],
    queries: &[Vec<f64>],
    truth: &[Vec<usize>],
    rng: &mut Rng,
) -> (f64, f64) {
    let d = data[0].len();
    let (pd, pq) = (pca.transform_all(data), pca.transform_all(queries));
    let random = random_orthonormal(d, d, rng);
    let (rd, rq) = (apply_all(&random, &pd), apply_all(&random, &pq));
    let cut = |xs: &[Vec<f64>], k: usize| -> Vecs { xs.iter().map(|x| x[..k].to_vec()).collect() };
    println!(
        "\n=== Matryoshka-style prefixes: recall@10 using only the first d' of {d} coordinates ==="
    );
    println!(
        "  {:>4} {:>12} {:>20} {:>14} {:>22}",
        "d'", "PCA prefix", "PCA shortlist 50+rerank", "random prefix", "random shortlist+rerank"
    );
    let mut prev = 0.0;
    for k in [4usize, 8, 16, 32, d] {
        let mut row = vec![];
        for (xd, xq) in [(&pd, &pq), (&rd, &rq)] {
            let (sd, sq) = (cut(xd, k), cut(xq, k));
            let plain = mean_recall(&sq, &sd, truth);
            // two stage: shortlist 50 on the prefix, rerank with every coordinate
            let two: f64 = (0..xq.len())
                .map(|i| {
                    let mut c: Vec<(f64, usize)> = topk(&sq[i], &sd, 50)
                        .into_iter()
                        .map(|j| (dist2(&xq[i], &xd[j]), j))
                        .collect();
                    c.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
                    recall(
                        &c.iter().take(10).map(|p| p.1).collect::<Vec<_>>(),
                        &truth[i],
                    )
                })
                .sum::<f64>()
                / xq.len() as f64;
            assert!(
                two + 1e-12 >= plain,
                "reranking a superset of the prefix top-10 cannot lose a true neighbour"
            );
            row.push((plain, two));
        }
        println!(
            "  {k:>4} {:>12.3} {:>20.3} {:>14.3} {:>22.3}",
            row[0].0, row[0].1, row[1].0, row[1].1
        );
        if k < d {
            assert!(
                row[0].0 > row[1].0,
                "at d'={k} the importance-ordered prefix should win"
            );
        } else {
            assert!(
                (row[0].0 - 1.0).abs() < 1e-12 && (row[1].0 - 1.0).abs() < 1e-12,
                "full dimension is exact in any rotation"
            );
        }
        assert!(row[0].0 + 1e-9 >= prev);
        prev = row[0].0;
    }
    // exact top-10 with early abandonment: the partial squared distance is a lower bound on the full one
    let mut read = [0usize; 2];
    for (s, (xd, xq)) in [(&pd, &pq), (&rd, &rq)].into_iter().enumerate() {
        for (qi, q) in xq.iter().enumerate() {
            let mut best: Vec<(f64, usize)> = vec![]; // sorted, at most 10
            for (i, x) in xd.iter().enumerate() {
                let bound = if best.len() < 10 {
                    f64::INFINITY
                } else {
                    best[9].0
                };
                let mut acc = 0.0;
                let mut used = 0;
                for (a, b) in q.chunks(4).zip(x.chunks(4)) {
                    acc += dist2(a, b);
                    used += a.len();
                    if acc > bound {
                        break;
                    }
                }
                read[s] += used;
                if acc <= bound {
                    let at = best.partition_point(|e| (e.0, e.1) < (acc, i));
                    best.insert(at, (acc, i));
                    best.truncate(10);
                }
            }
            assert_eq!(
                best.iter().map(|p| p.1).collect::<Vec<_>>(),
                truth[qi],
                "pruned scan must be EXACT (basis {s}, query {qi})"
            );
        }
    }
    let full = queries.len() * data.len() * d;
    let percent = (
        100.0 * read[0] as f64 / full as f64,
        100.0 * read[1] as f64 / full as f64,
    );
    println!(
        "  exact search with early abandonment (identical results): coordinates read: PCA basis {:.1}%, random basis {:.1}%",
        percent.0, percent.1
    );
    assert!(
        read[0] * 2 < read[1],
        "PCA ordering should let the scan stop at least twice as early: {read:?}"
    );
    percent
}
