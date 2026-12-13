use diskann_vamana::data::{Mat, clustered, exact_knn, queries, recall};
use diskann_vamana::disk::{DiskIndex, Layout, SECTOR};
use diskann_vamana::l2;
use diskann_vamana::pq::Pq;
use diskann_vamana::vamana::Graph;
use std::time::Instant;

const N: usize = 10_000;
const DIM: usize = 32;
const CLUSTERS: usize = 20;
const R: usize = 32;
const LB: usize = 64;

fn mem_recall(data: &Mat, g: &Graph, qs: &Mat, truth: &[Vec<u32>], l: usize) -> (f64, f64) {
    let (mut rec, mut hops) = (0.0, 0.0);
    for (qi, t) in truth.iter().enumerate() {
        let q = qs.row(qi);
        let tr = g.search(g.medoid, l, &|x| l2(q, data.row(x as usize)));
        let ids: Vec<u32> = tr.list.iter().take(10).map(|e| e.1).collect();
        rec += recall(t, &ids);
        hops += tr.visited.len() as f64;
    }
    (rec / truth.len() as f64, hops / truth.len() as f64)
}

fn disk_run(ix: &DiskIndex, qs: &Mat, truth: &[Vec<u32>], l: usize, w: usize) -> (f64, f64, f64) {
    let (mut rec, mut reads, mut trips) = (0.0, 0.0, 0.0);
    for (qi, t) in truth.iter().enumerate() {
        let a = ix.search(qs.row(qi), 10, l, w);
        rec += recall(t, &a.ids);
        reads += a.stats.sector_reads as f64;
        trips += a.stats.round_trips as f64;
    }
    let n = truth.len() as f64;
    (rec / n, reads / n, trips / n)
}

fn main() {
    let data = clustered(N, DIM, CLUSTERS, 1);
    let qs = queries(1, 200, DIM, CLUSTERS, 2);
    let truth: Vec<Vec<u32>> = (0..qs.n).map(|i| exact_knn(&data, qs.row(i), 10)).collect();
    println!("{N} vectors, {DIM} dimensions, {CLUSTERS} clusters; {} queries with exact top-10 from a full scan", qs.n);

    println!("\n== 1. Three graphs, searched in memory with exact distances ==");
    let t = Instant::now();
    let g1 = Graph::build(&data, R, LB, 1.0, 1);
    let t1 = t.elapsed();
    let t = Instant::now();
    let g12 = Graph::build(&data, R, LB, 1.2, 1);
    let t12 = t.elapsed();
    let t = Instant::now();
    let gk = Graph::knn(&data, R);
    let tk = t.elapsed();
    println!("{:<16} {:>9} {:>8} {:>10} {:>8} {:>8} {:>8}", "graph", "build s", "degree", "reachable", "L=10", "L=30", "L=100");
    for (name, g, secs) in [("Vamana a=1.0", &g1, t1), ("Vamana a=1.2", &g12, t12), ("kNN (R=32)", &gk, tk)] {
        let mut cells = Vec::new();
        for l in [10, 30, 100] {
            let (r, h) = mem_recall(&data, g, &qs, &truth, l);
            cells.push(format!("{:.3}/{:.0}", r, h));
        }
        println!("{:<16} {:>9.1} {:>8.1} {:>10} {:>8} {:>8} {:>8}", name, secs.as_secs_f64(), g.avg_degree(), g.reachable(), cells[0], cells[1], cells[2]);
    }
    println!("(cells are recall@10 / nodes expanded per query)");

    println!("\n== 2. The alpha rule ==");
    println!("{:<7} {:>7} {:>10} {:>8} {:>12} {:>12} {:>14}", "alpha", "degree", "reachable", "L=10", "greedy ok", "greedy hops", "L for 0.95");
    let g11 = Graph::build(&data, R, LB, 1.1, 1);
    let g15 = Graph::build(&data, R, LB, 1.5, 1);
    for (a, g) in [(1.0f32, &g1), (1.1, &g11), (1.2, &g12), (1.5, &g15)] {
        let (r10, _) = mem_recall(&data, g, &qs, &truth, 10);
        // pure greedy walks (list of one) from the entry point to 300 nodes, asking for the node's own vector
        let (mut ok, mut hops) = (0, 0usize);
        for i in (0..N).step_by(N / 300) {
            let tr = g.search(g.medoid, 1, &|x| l2(data.row(i), data.row(x as usize)));
            if tr.visited.last().map(|v| v.1) == Some(i as u32) {
                ok += 1;
                hops += tr.visited.len();
            }
        }
        let tried = N.div_ceil(N / 300);
        let need = [10, 15, 20, 30, 40, 60, 100, 150].into_iter().find(|&l| mem_recall(&data, g, &qs, &truth, l).0 >= 0.95);
        println!("{a:<7} {:>7.1} {:>10} {:>8.3} {:>11.0}% {:>12.1} {:>14}", g.avg_degree(), g.reachable(), r10, 100.0 * ok as f64 / tried as f64, hops as f64 / ok.max(1) as f64, need.map_or("never".to_string(), |l| l.to_string()));
    }
    println!("(greedy ok = share of 300 nodes a walk with a list of one reaches from the medoid; hops = mean path length when it does)");

    println!("\n== 3. Product quantization ==");
    println!("{:<6} {:>12} {:>12} {:>16} {:>16}", "m", "bytes/vector", "mean sq err", "recall codes only", "recall re-ranked");
    let mut pq8 = None;
    for m in [2usize, 4, 8, 16] {
        let pq = Pq::train(&data, m, 256, 8, 3);
        let err: f64 = (0..2000).map(|i| l2(data.row(i), &pq.decode(&pq.encode(data.row(i)))) as f64).sum::<f64>() / 2000.0;
        let ix = DiskIndex::new(&data, &g12, pq.clone(), Layout::Identity);
        let (mut r_codes, mut r_full) = (0.0, 0.0);
        for (qi, t) in truth.iter().enumerate() {
            r_codes += recall(t, &ix.search_codes_only(qs.row(qi), 10, 50, 4).ids);
            r_full += recall(t, &ix.search(qs.row(qi), 10, 50, 4).ids);
        }
        println!("{m:<6} {:>12} {:>12.2} {:>16.3} {:>16.3}", m, err, r_codes / truth.len() as f64, r_full / truth.len() as f64);
        if m == 16 {
            pq8 = Some(pq);
        }
    }
    println!("(raw vectors are {} bytes; \"codes only\" ranks the nodes it expanded by their compressed distance, \"re-ranked\" by the full vectors it read on the way)", DIM * 4);

    println!("\n== 4. Disk search: list size and beam width ==");
    let pq_main = pq8.unwrap();
    let ix = DiskIndex::new(&data, &g12, pq_main.clone(), Layout::Identity);
    println!("record {} bytes, {} nodes per {} byte sector, {} sectors on disk ({} KB), {} bytes of codes in RAM", 4 * DIM + 4 + 4 * R, ix.per_sector, SECTOR, ix.sector_count(), ix.disk_bytes() / 1024, ix.ram_bytes());
    println!("{:<6} {:>5} {:>9} {:>14} {:>13} {:>16}", "L", "W", "recall@10", "sector reads", "round trips", "modelled us");
    for l in [10usize, 20, 40, 80, 160] {
        for w in [1usize, 4, 8] {
            let (r, reads, trips) = disk_run(&ix, &qs, &truth, l, w);
            println!("{l:<6} {w:>5} {r:>9.3} {reads:>14.1} {trips:>13.1} {:>16.0}", trips * 100.0);
        }
    }
    println!("(modelled latency = round trips x 100 us, the cost of one SSD random read at modest queue depth; a model, not a measurement)");

    println!("\n== 5. Layout and cache ==");
    let ix_bfs = DiskIndex::new(&data, &g12, pq_main.clone(), Layout::Bfs);
    let (_, reads_id, trips_id) = disk_run(&ix, &qs, &truth, 50, 4);
    let (_, reads_bfs, trips_bfs) = disk_run(&ix_bfs, &qs, &truth, 50, 4);
    println!("L=50, W=4: identity layout {reads_id:.1} sector reads, {trips_id:.1} round trips; BFS-order layout {reads_bfs:.1} sector reads, {trips_bfs:.1} round trips");
    println!("{:<12} {:>13} {:>10} {:>13} {:>13}", "cache depth", "nodes cached", "RAM KB", "sector reads", "round trips");
    let mut ix_c = DiskIndex::new(&data, &g12, pq_main.clone(), Layout::Identity);
    let mut last: Option<f64> = None;
    for depth in 0..=3 {
        ix_c.set_cache(depth);
        let (r, reads, trips) = disk_run(&ix_c, &qs, &truth, 50, 4);
        println!("{depth:<12} {:>13} {:>10} {:>13.1} {:>13.1}", ix_c.cache_nodes(), ix_c.ram_bytes() / 1024, reads, trips);
        if let Some(prev) = last {
            assert!((r - prev).abs() < 1e-12, "the cache must not change answers");
        }
        last = Some(r);
    }

    println!("\n== 6. What a billion vectors costs ==");
    let (n, d, r, m) = (1_000_000_000u64, 128u64, 64u64, 32u64);
    let rec = 4 * d + 4 + 4 * r;
    let per = SECTOR as u64 / rec;
    println!("1e9 vectors, d=128 floats, R=64, PQ {m} bytes: record {rec} B, {per} per sector, {} GB on SSD, {} GB of codes in RAM, versus {} GB of vectors alone", n.div_ceil(per) * SECTOR as u64 / 1_000_000_000, n * m / 1_000_000_000, n * 4 * d / 1_000_000_000);

    // checks the demo stands behind
    let (rg, hg) = mem_recall(&data, &g12, &qs, &truth, 30);
    let (rk, _) = mem_recall(&data, &gk, &qs, &truth, 30);
    assert!(rg > rk, "Vamana should beat the kNN graph at equal L");
    assert!(rg > 0.9, "{rg} {hg}");
    assert!(reads_bfs < reads_id);
    println!("\nall assertions passed");
}
