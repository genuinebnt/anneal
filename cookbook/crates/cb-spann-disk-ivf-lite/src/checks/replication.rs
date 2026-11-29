//! Experiment 1: replication at a fixed nprobe. The same centroids with and without replicas; the closure and RNG rules
//! on a sample of vectors; replication never lowers recall.

use crate::checks::run_spann;
use crate::data::{Mat, exact_topk};
use crate::spann::{Layout, REPL_EPS, Spann, balanced_kmeans};
use crate::{Rng, l2};

pub(crate) fn replication_study(
    name: &str,
    data: &Mat,
    queries: &Mat,
    k_cent: usize,
    must_gain: bool,
    rng: &mut Rng,
) {
    let truth: Vec<Vec<u32>> = (0..queries.n)
        .map(|i| exact_topk(queries.row(i), data, 10))
        .collect();
    let cap = (1.25 * data.n as f64 / k_cent as f64).ceil() as usize;
    let (cents, assign) = balanced_kmeans(data, k_cent, cap, 6, rng);
    let mut load = vec![0usize; k_cent];
    for a in &assign {
        load[*a] += 1;
    }
    assert!(
        *load.iter().max().unwrap() <= cap,
        "balanced k-means exceeded its capacity"
    );
    let (plain, _) = Spann::build(data, &cents, k_cent, 0.0, 1, Layout::Aligned);
    let (repl, chosen) = Spann::build(data, &cents, k_cent, REPL_EPS, 8, Layout::Aligned);
    // closure + RNG invariants for a sample of vectors
    for i in (0..data.n).step_by(37) {
        let ch = &chosen[i];
        let d = |c: usize| l2(data.row(i), &cents[c * data.dim..(c + 1) * data.dim]);
        let best = (0..k_cent).map(d).fold(f32::INFINITY, f32::min);
        assert!(
            (d(ch[0]) - best).abs() <= 1e-4 * best.max(1.0),
            "first replica must be the nearest centroid"
        );
        for (j, &c) in ch.iter().enumerate().skip(1) {
            assert!(
                d(c).sqrt() <= (1.0 + REPL_EPS) * best.sqrt() + 1e-4,
                "closure rule violated"
            );
            for &s in &ch[..j] {
                let cs = l2(
                    &cents[c * data.dim..(c + 1) * data.dim],
                    &cents[s * data.dim..(s + 1) * data.dim],
                );
                assert!(cs >= d(c) - 1e-4, "RNG rule violated");
            }
        }
    }
    // every vector is in at least one list
    assert!(chosen.iter().all(|c| !c.is_empty()));
    let mut line = format!(
        "{name:<18} replication x{:.2} (max {} copies), space {:.1} MiB vs {:.1} MiB |",
        repl.replicas_total as f64 / data.n as f64,
        repl.max_replicas,
        repl.dev.size_bytes() as f64 / 1048576.0,
        plain.dev.size_bytes() as f64 / 1048576.0
    );
    let mut gain_np1 = 0.0;
    for nprobe in [1usize, 2, 3, 5] {
        let (a, b) = (
            run_spann(&plain, queries, &truth, nprobe, 1e9, ""),
            run_spann(&repl, queries, &truth, nprobe, 1e9, ""),
        );
        line += &format!(" np={nprobe}: {:.3}->{:.3}", a.recall, b.recall);
        assert!(
            b.recall + 1e-12 >= a.recall,
            "{name}: replication lowered recall at nprobe {nprobe} ({:.3} -> {:.3})",
            a.recall,
            b.recall
        );
        if nprobe == 1 {
            gain_np1 = b.recall - a.recall;
        }
    }
    println!("{line}");
    if must_gain {
        assert!(
            gain_np1 > 0.1,
            "{name}: replication should raise recall@10 at nprobe=1 on boundary-heavy data (gain {gain_np1:.3})"
        );
    }
}
