//! The harness: run every query against an index at one effort, score it with distances recomputed from the ids,
//! sweep the efforts, and print the table with the Pareto frontier marked.

use std::collections::HashSet;
use std::time::Instant;

use crate::data::{Hits, Mat, exact_topk, l2};
use crate::index::AnnIndex;
use crate::metrics::{Point, approx_ratio, distance_recall, id_recall, pareto, percentile};

#[derive(Clone)]
pub(crate) struct Measurement {
    pub(crate) index: &'static str,
    pub(crate) effort: usize,
    pub(crate) id_recall: f64,
    pub(crate) dist_recall: f64,
    pub(crate) ratio: f64,
    pub(crate) missing: usize,
    pub(crate) dist_comps: f64,
    /// printed only
    qps: f64,
    /// microseconds; printed only
    p50: f64,
    p95: f64,
    p99: f64,
    pub(crate) per_query_recall: Vec<f64>,
}
pub(crate) fn ground_truth(data: &Mat, queries: &Mat, k: usize) -> Vec<Hits> {
    (0..queries.n)
        .map(|i| exact_topk(queries.row(i), data, k))
        .collect()
}
pub(crate) fn evaluate(
    ix: &dyn AnnIndex,
    data: &Mat,
    queries: &Mat,
    truth: &[Hits],
    k: usize,
    effort: usize,
) -> Measurement {
    let (mut lat, mut results, mut comps) = (Vec::with_capacity(queries.n), vec![], 0usize);
    let start = Instant::now();
    for i in 0..queries.n {
        let t = Instant::now();
        let (hits, c) = ix.search(data, queries.row(i), k, effort);
        lat.push(t.elapsed().as_secs_f64() * 1e6);
        comps += c;
        results.push(hits);
    }
    let total = start.elapsed().as_secs_f64();
    lat.sort_by(f64::total_cmp);
    // scoring happens outside the timed loop, with distances recomputed from the ids: never trust an index's own distances
    let (mut idr, mut ratio, mut missing, mut per) = (0.0, 0.0, 0, vec![]);
    let mut dr_sum = 0.0;
    for (i, hits) in results.iter().enumerate() {
        let exact: Hits = hits
            .iter()
            .map(|&(_, id)| (l2(queries.row(i), data.row(id as usize)), id))
            .collect();
        let ids: Vec<u32> = exact.iter().map(|h| h.1).collect();
        let tids: Vec<u32> = truth[i].iter().map(|h| h.1).collect();
        idr += id_recall(&ids, &tids);
        let dr = distance_recall(&exact, &truth[i], 0.0);
        dr_sum += dr;
        per.push(dr);
        ratio += approx_ratio(&exact, &truth[i]);
        missing += truth[i].len().saturating_sub(exact.len());
    }
    let nq = queries.n as f64;
    Measurement {
        index: ix.name(),
        effort,
        id_recall: idr / nq,
        dist_recall: dr_sum / nq,
        ratio: ratio / nq,
        missing,
        dist_comps: comps as f64 / nq,
        qps: nq / total.max(1e-12),
        p50: percentile(&lat, 50.0),
        p95: percentile(&lat, 95.0),
        p99: percentile(&lat, 99.0),
        per_query_recall: per,
    }
}
pub(crate) fn sweep(
    ix: &dyn AnnIndex,
    data: &Mat,
    queries: &Mat,
    truth: &[Hits],
    k: usize,
) -> Vec<Measurement> {
    ix.efforts()
        .into_iter()
        .map(|e| evaluate(ix, data, queries, truth, k, e))
        .collect()
}
pub(crate) fn print_table(ms: &[Measurement]) {
    let points: Vec<Point> = ms
        .iter()
        .map(|m| Point {
            label: format!("{} {}", m.index, m.effort),
            recall: m.dist_recall,
            cost: m.dist_comps,
        })
        .collect();
    let front: HashSet<usize> = pareto(&points).into_iter().collect();
    println!(
        "  {:<10} {:>6} {:>7} {:>7} {:>6} {:>10} | {:>8} {:>7} {:>7} {:>7}  pareto",
        "index",
        "effort",
        "rec(id)",
        "rec(d)",
        "ratio",
        "dist/query",
        "QPS*",
        "p50us*",
        "p95us*",
        "p99us*"
    );
    for (i, m) in ms.iter().enumerate() {
        println!(
            "  {:<10} {:>6} {:>7.3} {:>7.3} {:>6.3} {:>10.0} | {:>8.0} {:>7.0} {:>7.0} {:>7.0}  {}",
            m.index,
            m.effort,
            m.id_recall,
            m.dist_recall,
            m.ratio,
            m.dist_comps,
            m.qps,
            m.p50,
            m.p95,
            m.p99,
            if front.contains(&i) { "*" } else { "" }
        );
    }
}

/// Cheapest measured configuration of `index` that reaches the target recall.
pub(crate) fn cost_at(ms: &[Measurement], index: &str, target: f64) -> Option<f64> {
    ms.iter()
        .filter(|m| m.index == index && m.dist_recall >= target)
        .map(|m| m.dist_comps)
        .min_by(f64::total_cmp)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Rng;
    use crate::data::clusters;
    use crate::index::Brute;

    #[test]
    fn brute_force_scores_perfectly_and_cost_at_reports_what_it_reached() {
        let mut rng = Rng::new(9);
        let (data, queries) = clusters(320, 6, 4, 2.0, 1.0, &mut rng).split(300);
        let truth = ground_truth(&data, &queries, 5);
        let ms = sweep(&Brute, &data, &queries, &truth, 5);
        let m = &ms[0];
        assert_eq!(
            (m.id_recall, m.dist_recall, m.ratio, m.missing),
            (1.0, 1.0, 1.0, 0)
        );
        assert_eq!(m.dist_comps, 300.0);
        assert_eq!(cost_at(&ms, "brute", 0.95), Some(300.0));
        assert_eq!(cost_at(&ms, "ivf-lite", 0.5), None);
    }
}
