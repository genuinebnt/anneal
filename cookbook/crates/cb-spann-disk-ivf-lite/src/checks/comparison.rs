//! Experiment 3, the main comparison on an 8-dim manifold: exactness, the device counters against the layout model, packed
//! against page-aligned lists, the SPANN sweep, the graph baseline, and the cheapest config of each at recall >= 0.95.

use crate::checks::{DIM, Row, print_rows, run_spann};
use crate::data::{Mat, anisotropic, exact_topk};
use crate::device::BLOCK;
use crate::graph::{DiskGraph, Graph};
use crate::spann::{Layout, REPL_EPS, Spann, balanced_kmeans};
use crate::{Rng, recall};

/// Returns the blocks read for nprobe = 8 over all queries: packed lists, then page-aligned ones.
#[allow(clippy::needless_range_loop)] // the loop walks query numbers, which index both the queries and their truth
pub fn main_comparison(rng: &mut Rng) -> (u64, u64) {
    let (n, dim, nq, k_cent) = (16_000usize, DIM, 150usize, 160usize);
    println!(
        "\n=== main comparison on an 8-dim manifold embedded in {dim} dims: n={n}, {k_cent} centroids, entry = {} bytes, block = {BLOCK} ===",
        4 + 4 * dim
    );
    let all = anisotropic(n + nq, dim, 8, rng);
    let queries = Mat {
        n: nq,
        dim,
        v: all.v[n * dim..].to_vec(),
    };
    let data = Mat {
        n,
        dim,
        v: all.v[..n * dim].to_vec(),
    };
    let truth: Vec<Vec<u32>> = (0..nq)
        .map(|i| exact_topk(queries.row(i), &data, 10))
        .collect();
    let cap = (1.25 * n as f64 / k_cent as f64).ceil() as usize;
    let t0 = std::time::Instant::now();
    let (cents, _) = balanced_kmeans(&data, k_cent, cap, 6, rng);
    println!(
        "balanced k-means: {:.1}s (cap {cap} per list)",
        t0.elapsed().as_secs_f64()
    );
    let (packed, _) = Spann::build(&data, &cents, k_cent, REPL_EPS, 8, Layout::Packed);
    let (aligned, _) = Spann::build(&data, &cents, k_cent, REPL_EPS, 8, Layout::Aligned);
    let sizes: Vec<usize> = aligned.dir.iter().map(|d| d.1).collect();
    println!(
        "posting lists: min {} / mean {:.0} / max {} entries; replication x{:.2}; packed file {:.1} KiB, aligned file {:.1} KiB (+{:.1}% padding)",
        sizes.iter().min().unwrap(),
        sizes.iter().sum::<usize>() as f64 / k_cent as f64,
        sizes.iter().max().unwrap(),
        aligned.replicas_total as f64 / n as f64,
        packed.dev.size_bytes() as f64 / 1024.0,
        aligned.dev.size_bytes() as f64 / 1024.0,
        100.0 * (aligned.dev.size_bytes() as f64 / packed.dev.size_bytes() as f64 - 1.0)
    );

    // (1) exactness when nothing is pruned and everything is probed
    for i in 0..30 {
        let (got, st) = aligned.search(queries.row(i), 10, k_cent, 1e9);
        assert_eq!(st.postings, k_cent);
        assert_eq!(
            recall(&got, &truth[i]),
            1.0,
            "probing every list must be exact"
        );
    }
    // (2) device counters == layout model, per query, both layouts
    for sp in [&packed, &aligned] {
        for i in 0..nq {
            sp.dev.reset();
            sp.search(queries.row(i), 10, 6, 0.3);
            assert_eq!(
                sp.dev.blocks_read.get(),
                sp.model_probe_blocks(queries.row(i), 6, 0.3),
                "device block count disagrees with the layout model"
            );
        }
    }
    let (mut bp, mut ba) = (0, 0);
    for i in 0..nq {
        packed.dev.reset();
        aligned.dev.reset();
        packed.search(queries.row(i), 10, 8, 1e9);
        aligned.search(queries.row(i), 10, 8, 1e9);
        bp += packed.dev.blocks_read.get();
        ba += aligned.dev.blocks_read.get();
    }
    println!(
        "layout: blocks read for nprobe=8 over {nq} queries: packed {bp}, page-aligned {ba} ({:.1}% fewer)",
        100.0 * (1.0 - ba as f64 / bp as f64)
    );
    assert!(
        ba <= bp,
        "page-aligned lists can never need more blocks than packed ones"
    );

    // SPANN sweep
    let configs: [(usize, f32, &str); 9] = [
        (1, 1e9, "nprobe=1"),
        (2, 1e9, "nprobe=2"),
        (4, 1e9, "nprobe=4"),
        (8, 1e9, "nprobe=8"),
        (16, 1e9, "nprobe=16"),
        (16, 0.05, "nprobe<=16, eps_q=0.05"),
        (16, 0.10, "nprobe<=16, eps_q=0.10"),
        (16, 0.20, "nprobe<=16, eps_q=0.20"),
        (32, 0.30, "nprobe<=32, eps_q=0.30"),
    ];
    let spann_rows: Vec<Row> = configs
        .iter()
        .map(|&(np, e, l)| run_spann(&aligned, &queries, &truth, np, e, l))
        .collect();
    print_rows("SPANN-lite (aligned, replicated):", &spann_rows);

    // graph baseline
    let t0 = std::time::Instant::now();
    let g = Graph::build(&data, 12, 80);
    let dg = DiskGraph::build(&data, &g);
    println!(
        "\ngraph built in {:.1}s; {} records/block, file {:.1} KiB; in-RAM SQ8 copy {:.1} KiB (SPANN keeps only {} centroids = {:.1} KiB in RAM)",
        t0.elapsed().as_secs_f64(),
        dg.per_block,
        dg.dev.size_bytes() as f64 / 1024.0,
        dg.sq.len() as f64 / 1024.0,
        k_cent,
        (k_cent * dim * 4) as f64 / 1024.0
    );
    let mut graph_rows = vec![];
    for l in [10usize, 15, 20, 30, 50, 80] {
        dg.dev.reset();
        let (mut r, mut exp) = (0.0, 0usize);
        for i in 0..nq {
            let (got, e) = dg.search(queries.row(i), 10, l);
            r += recall(&got, &truth[i]);
            exp += e;
        }
        assert_eq!(
            dg.dev.blocks_read.get() as usize,
            exp,
            "one block per expansion (records never straddle blocks)"
        );
        let nqf = nq as f64;
        graph_rows.push(Row {
            label: format!("list size L={l}"),
            recall: r / nqf,
            blocks: exp as f64 / nqf,
            requests: dg.dev.requests.get() as f64 / nqf,
            lat: dg.dev.latency_us() / nqf,
        });
    }
    print_rows(
        "DiskANN-style graph (record per node, SQ8 in RAM):",
        &graph_rows,
    );
    // (6) summary at recall >= 0.95
    let best = |rows: &[Row]| {
        rows.iter()
            .filter(|r| r.recall >= 0.95)
            .min_by(|a, b| a.lat.total_cmp(&b.lat))
            .map(|r| (r.label.clone(), r.blocks, r.requests, r.lat))
    };
    let (s, d) = (best(&spann_rows), best(&graph_rows));
    println!("\ncheapest config with recall >= 0.95:\n  SPANN-lite : {s:?}\n  graph      : {d:?}");
    assert!(
        s.is_some() && d.is_some(),
        "both indexes must be able to reach recall 0.95"
    );
    (bp, ba)
}
