//! Fusing two ranked lists: reciprocal rank fusion (ranks only) and weighted min-max fusion (scores), and nDCG@k to
//! judge them.

use std::collections::HashMap;
pub(crate) const RRF_C: f64 = 60.0;
/// Reciprocal rank fusion over ranked id lists (best first). Ties are broken by smaller id so the result is deterministic.
pub(crate) fn fuse_rrf(lists: &[Vec<usize>], k: usize) -> Vec<usize> {
    let mut score: HashMap<usize, f64> = HashMap::new();
    for l in lists {
        for (rank, d) in l.iter().enumerate() {
            *score.entry(*d).or_default() += 1.0 / (RRF_C + rank as f64 + 1.0);
        }
    }
    let mut v: Vec<(usize, f64)> = score.into_iter().collect();
    v.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
    v.into_iter().take(k).map(|p| p.0).collect()
}

/// Weighted fusion: min-max normalise each list's scores to [0,1], missing doc = 0, score = w*a + (1-w)*b.
pub(crate) fn fuse_weighted(
    a: &[(usize, f64)],
    b: &[(usize, f64)],
    w: f64,
    k: usize,
) -> Vec<usize> {
    let norm = |l: &[(usize, f64)]| -> HashMap<usize, f64> {
        let (hi, lo) = (
            l.first().map_or(1.0, |x| x.1),
            l.last().map_or(0.0, |x| x.1),
        );
        l.iter()
            .map(|(d, s)| (*d, if hi > lo { (s - lo) / (hi - lo) } else { 1.0 }))
            .collect()
    };
    let (na, nb) = (norm(a), norm(b));
    let mut ids: Vec<usize> = na.keys().chain(nb.keys()).copied().collect();
    ids.sort();
    ids.dedup();
    let mut v: Vec<(usize, f64)> = ids
        .into_iter()
        .map(|d| {
            (
                d,
                w * na.get(&d).unwrap_or(&0.0) + (1.0 - w) * nb.get(&d).unwrap_or(&0.0),
            )
        })
        .collect();
    v.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
    v.into_iter().take(k).map(|p| p.0).collect()
}
pub(crate) fn ndcg_at(
    ranked: &[usize],
    relevant: &std::collections::HashSet<usize>,
    k: usize,
) -> f64 {
    let dcg: f64 = ranked
        .iter()
        .take(k)
        .enumerate()
        .filter(|(_, d)| relevant.contains(d))
        .map(|(i, _)| 1.0 / (i as f64 + 2.0).log2())
        .sum();
    let ideal: f64 = (0..relevant.len().min(k))
        .map(|i| 1.0 / (i as f64 + 2.0).log2())
        .sum();
    if ideal == 0.0 { 0.0 } else { dcg / ideal }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn a_doc_in_both_lists_beats_one_in_a_single_list() {
        assert_eq!(fuse_rrf(&[vec![1, 2], vec![2, 3]], 3), [2, 1, 3]);
    }

    #[test]
    fn weighted_fusion_at_w_1_keeps_the_first_list_order() {
        let a = [(5, 0.9), (3, 0.5), (8, 0.1)];
        let b = [(3, 9.0), (7, 1.0)];
        assert_eq!(fuse_weighted(&a, &b, 1.0, 3), [5, 3, 7]);
    }

    #[test]
    fn ndcg_is_1_for_a_perfect_ranking_and_0_without_hits() {
        let rel: HashSet<usize> = [4, 9].into_iter().collect();
        assert!((ndcg_at(&[9, 4, 1], &rel, 10) - 1.0).abs() < 1e-12);
        assert_eq!(ndcg_at(&[1, 2, 3], &rel, 10), 0.0);
        assert!(ndcg_at(&[1, 9, 4], &rel, 10) < 1.0);
    }
}
