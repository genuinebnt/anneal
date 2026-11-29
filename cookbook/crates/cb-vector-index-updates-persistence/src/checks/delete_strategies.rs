//! Part A: the three delete strategies on one 3000-vector graph, at 30%, 60% and 80% deletes. It prints recall,
//! distance calls per query and degree, and checks that the repaired graph never links to a removed node.

use std::collections::{BTreeMap, HashSet};

use crate::checks::support::{clustered, exact_topk, recall};
use crate::graph::Graph;
use crate::util::Rng;

pub fn part_a_delete_strategies() {
    println!("=== PART A: deleting from a proximity graph (n=3000, dim=16, k=10, ef=20) ===");
    let mut rng = Rng::new(0x873_A);
    let data = clustered(3000 + 150, 16, 25, &mut rng);
    let queries = data[3000..].to_vec();
    let mut g = Graph::new(16, 12);
    for (i, v) in data[..3000].iter().enumerate() {
        g.insert(i as u64, v, 64);
    }
    println!(
        "{:>8} {:<10} {:>9} {:>12} {:>12}",
        "deleted", "strategy", "recall@10", "dist calls/q", "avg degree"
    );
    for frac in [0.3, 0.6, 0.8] {
        let mut order: Vec<usize> = (0..3000).collect();
        for i in (1..order.len()).rev() {
            order.swap(i, rng.below(i + 1));
        }
        let victims: Vec<usize> = order[..(3000.0 * frac) as usize].to_vec();
        let gone: HashSet<u64> = victims.iter().map(|&v| v as u64).collect();
        let live: BTreeMap<u64, Vec<f32>> = (0..3000)
            .filter(|i| !gone.contains(&(*i as u64)))
            .map(|i| (i as u64, data[i].clone()))
            .collect();
        let truth: Vec<Vec<u64>> = queries
            .iter()
            .map(|q| exact_topk(q, &live, 10).into_iter().map(|p| p.1).collect())
            .collect();

        let mut tomb = g.clone();
        for &v in &victims {
            tomb.dead[v] = true;
        }
        let mut rep = g.clone();
        for &v in &victims {
            rep.delete_repair(v as u32);
        }
        let mut rebuilt = Graph::new(16, 12);
        for (id, v) in tomb.live_ids() {
            rebuilt.insert(id, &v, 64);
        }
        let mut recalls = vec![];
        for (name, gr) in [
            ("tombstone", &tomb),
            ("repair", &rep),
            ("rebuild", &rebuilt),
        ] {
            let (mut rsum, mut calls) = (0.0, 0u64);
            for (q, t) in queries.iter().zip(&truth) {
                let (ids, c) = gr.search_live(q, 10, 20);
                assert!(
                    ids.iter().all(|id| !gone.contains(id)),
                    "{name} returned a deleted id"
                );
                rsum += recall(&ids, t);
                calls += c;
            }
            let live_nodes = (0..gr.n())
                .filter(|&i| {
                    !gr.removed[i] && !(name == "tombstone" && gr.dead[i])
                        || name == "tombstone" && !gr.removed[i]
                })
                .count()
                .max(1);
            let deg = gr.nbrs.iter().map(|l| l.len()).sum::<usize>() as f64 / live_nodes as f64;
            println!(
                "{:>7.0}% {:<10} {:>9.3} {:>12.0} {:>12.1}",
                frac * 100.0,
                name,
                rsum / queries.len() as f64,
                calls as f64 / queries.len() as f64,
                deg
            );
            recalls.push(rsum / queries.len() as f64);
        }
        // repair invariant: no surviving node links to a removed node; removed nodes have no links
        for i in 0..rep.n() {
            if rep.removed[i] {
                assert!(rep.nbrs[i].is_empty());
            } else {
                assert!(
                    rep.nbrs[i].iter().all(|&x| !rep.removed[x as usize]),
                    "repaired graph still links to a deleted node"
                );
            }
        }
        assert!(recalls[2] >= 0.9, "rebuilt graph recall {:.3}", recalls[2]);
        assert!(recalls[1] >= 0.8, "repaired graph recall {:.3}", recalls[1]);
        assert!(
            recalls[0] >= 0.8,
            "tombstone graph recall {:.3}",
            recalls[0]
        );
    }
}
