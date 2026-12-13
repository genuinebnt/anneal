use diskann_vamana::data::{Mat, clustered, exact_knn, queries, recall};
use diskann_vamana::disk::{DiskIndex, Layout, SECTOR};
use diskann_vamana::pq::Pq;
use diskann_vamana::vamana::{Graph, robust_prune};
use diskann_vamana::{Rng, l2};
use std::sync::OnceLock;

const N: usize = 2000;
const DIM: usize = 16;
const R: usize = 16;

struct Fx {
    data: Mat,
    qs: Mat,
    truth: Vec<Vec<u32>>,
    g1: Graph,
    g12: Graph,
    knn: Graph,
    pq: Pq,
}

fn fx() -> &'static Fx {
    static F: OnceLock<Fx> = OnceLock::new();
    F.get_or_init(|| {
        let data = clustered(N, DIM, 8, 1);
        let qs = queries(1, 100, DIM, 8, 2);
        let truth = (0..qs.n).map(|i| exact_knn(&data, qs.row(i), 10)).collect();
        let g1 = Graph::build(&data, R, 32, 1.0, 1);
        let g12 = Graph::build(&data, R, 32, 1.2, 1);
        let knn = Graph::knn(&data, R);
        let pq = Pq::train(&data, 8, 256, 6, 3);
        Fx { data, qs, truth, g1, g12, knn, pq }
    })
}

fn mem_recall(f: &Fx, g: &Graph, l: usize) -> f64 {
    let mut r = 0.0;
    for (qi, t) in f.truth.iter().enumerate() {
        let q = f.qs.row(qi);
        let tr = g.search(g.medoid, l, &|x| l2(q, f.data.row(x as usize)));
        r += recall(t, &tr.list.iter().take(10).map(|e| e.1).collect::<Vec<_>>());
    }
    r / f.truth.len() as f64
}

fn disk_recall(f: &Fx, ix: &DiskIndex, l: usize, w: usize) -> f64 {
    f.truth.iter().enumerate().map(|(qi, t)| recall(t, &ix.search(f.qs.row(qi), 10, l, w).ids)).sum::<f64>() / f.truth.len() as f64
}

// ---- RobustPrune --------------------------------------------------------------------------------------------------------------------

fn line(points: &[[f32; 2]]) -> Mat {
    Mat { n: points.len(), dim: 2, v: points.iter().flatten().copied().collect() }
}

#[test]
fn alpha_decides_whether_a_node_behind_another_keeps_its_own_edge() {
    // p at the origin, a at distance 1 on the x axis, b at distance 2 behind it, c far off to the side
    let m = line(&[[0.0, 0.0], [1.0, 0.0], [2.0, 0.0], [0.0, 3.0]]);
    let cands: Vec<(f32, u32)> = (1..4).map(|i| (l2(m.row(0), m.row(i)), i as u32)).collect();
    assert_eq!(robust_prune(&m, 0, &cands, 1.0, 8), vec![1, 3], "b is reachable through a, so the plain rule drops it");
    assert_eq!(robust_prune(&m, 0, &cands, 1.5, 8), vec![1, 3], "still dominated: 1.5 * d(a,b) = 1.5 < d(p,b) = 2");
    assert_eq!(robust_prune(&m, 0, &cands, 2.5, 8), vec![1, 2, 3], "with alpha above 2 the longer edge to b survives");
}

#[test]
fn pruned_lists_obey_the_rule_the_cap_and_basic_hygiene() {
    let f = fx();
    let mut rng = Rng(9);
    for alpha in [1.0f32, 1.2, 1.5] {
        for _ in 0..50 {
            let p = rng.below(N) as u32;
            let cands: Vec<(f32, u32)> = (0..80).map(|_| rng.below(N) as u32).map(|x| (l2(f.data.row(p as usize), f.data.row(x as usize)), x)).collect();
            let out = robust_prune(&f.data, p, &cands, alpha, R);
            assert!(out.len() <= R);
            assert!(!out.contains(&p), "no self loop");
            let mut sorted = out.clone();
            sorted.sort();
            sorted.dedup();
            assert_eq!(sorted.len(), out.len(), "no duplicate edges");
            // the nearest candidate is always kept
            let nearest = cands.iter().filter(|c| c.1 != p).min_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1))).map(|c| c.1);
            assert_eq!(out.first().copied(), nearest);
            // no kept edge is alpha-dominated by one kept before it
            for (i, &b) in out.iter().enumerate() {
                for &a in &out[..i] {
                    let (dab, dpb) = (l2(f.data.row(a as usize), f.data.row(b as usize)), l2(f.data.row(p as usize), f.data.row(b as usize)));
                    assert!(alpha * alpha * dab > dpb, "{a} dominates {b} at alpha {alpha}");
                }
            }
        }
    }
}

#[test]
fn a_larger_alpha_keeps_more_edges() {
    let f = fx();
    let mut rng = Rng(10);
    let (mut s1, mut s2) = (0, 0);
    for _ in 0..100 {
        let p = rng.below(N) as u32;
        let cands: Vec<(f32, u32)> = (0..120).map(|_| rng.below(N) as u32).map(|x| (l2(f.data.row(p as usize), f.data.row(x as usize)), x)).collect();
        s1 += robust_prune(&f.data, p, &cands, 1.0, 1000).len();
        s2 += robust_prune(&f.data, p, &cands, 1.5, 1000).len();
    }
    assert!(s2 > s1, "{s2} vs {s1}");
}

// ---- the graph ----------------------------------------------------------------------------------------------------------------------

#[test]
fn built_graphs_respect_degree_and_hygiene_and_are_connected() {
    let f = fx();
    for g in [&f.g1, &f.g12] {
        for (i, nb) in g.nbrs.iter().enumerate() {
            assert!(nb.len() <= R, "node {i} has degree {}", nb.len());
            assert!(!nb.contains(&(i as u32)));
            let mut s = nb.clone();
            s.sort();
            s.dedup();
            assert_eq!(s.len(), nb.len());
        }
        assert!(g.reachable() as f64 >= 0.995 * N as f64, "{} reachable", g.reachable());
    }
    // the medoid is the data point nearest to the centroid
    let mut mean = vec![0.0f32; DIM];
    for i in 0..N {
        for (m, x) in mean.iter_mut().zip(f.data.row(i)) {
            *m += x / N as f32;
        }
    }
    let best = (0..N).min_by(|&a, &b| l2(&mean, f.data.row(a)).total_cmp(&l2(&mean, f.data.row(b)))).unwrap() as u32;
    assert_eq!(f.g12.medoid, best);
}

#[test]
fn building_is_deterministic() {
    let f = fx();
    let again = Graph::build(&f.data, R, 32, 1.2, 1);
    assert_eq!(again.nbrs, f.g12.nbrs);
    assert_ne!(Graph::build(&f.data, R, 32, 1.2, 2).nbrs, f.g12.nbrs);
}

#[test]
fn alpha_above_one_gives_a_denser_graph() {
    let f = fx();
    assert!(f.g12.avg_degree() > f.g1.avg_degree() + 2.0, "{} vs {}", f.g12.avg_degree(), f.g1.avg_degree());
}

#[test]
fn searching_for_a_stored_vector_finds_it_first() {
    let f = fx();
    let mut found = 0;
    for i in (0..N).step_by(20) {
        let q = f.data.row(i);
        let tr = f.g12.search(f.g12.medoid, 64, &|x| l2(q, f.data.row(x as usize)));
        found += (tr.list[0].1 == i as u32) as usize;
    }
    assert!(found >= 98, "{found} of 100");
}

#[test]
fn search_with_a_list_as_long_as_the_data_visits_every_reachable_node() {
    let f = fx();
    let q = f.qs.row(0);
    let tr = f.g12.search(f.g12.medoid, N, &|x| l2(q, f.data.row(x as usize)));
    assert_eq!(tr.visited.len(), f.g12.reachable());
    let want = exact_knn(&f.data, q, 1)[0];
    assert_eq!(tr.list[0].1, want);
}

#[test]
fn vamana_reaches_high_recall_and_the_knn_graph_does_not() {
    let f = fx();
    assert!(mem_recall(f, &f.g12, 30) > 0.95, "{}", mem_recall(f, &f.g12, 30));
    assert!(mem_recall(f, &f.knn, 30) < 0.5, "{}", mem_recall(f, &f.knn, 30));
    assert!(f.knn.reachable() < N / 2, "the kNN graph splits into clusters it cannot cross: {} reachable", f.knn.reachable());
}

#[test]
fn recall_does_not_fall_as_the_list_grows() {
    let f = fx();
    let mut last = 0.0;
    for l in [10, 20, 40, 80, 160] {
        let r = mem_recall(f, &f.g12, l);
        assert!(r >= last - 0.005, "L={l}: {r} after {last}");
        last = r;
    }
    assert!(last > 0.99);
}

// ---- product quantization -----------------------------------------------------------------------------------------------------------

#[test]
fn adc_equals_the_distance_to_the_decoded_vector() {
    let f = fx();
    for i in (0..N).step_by(97) {
        let code = f.pq.encode(f.data.row(i));
        assert_eq!(code.len(), 8);
        let q = f.qs.row(i % f.qs.n);
        let table = f.pq.table(q);
        let adc = f.pq.adc(&table, &code);
        let direct = l2(q, &f.pq.decode(&code));
        assert!((adc - direct).abs() <= 1e-3 * direct.max(1.0), "{adc} vs {direct}");
    }
}

#[test]
fn encoding_picks_the_nearest_centre_in_every_piece() {
    let f = fx();
    let v = f.data.row(5);
    let code = f.pq.encode(v);
    for (s, &c) in code.iter().enumerate() {
        let piece = &v[s * f.pq.dsub..(s + 1) * f.pq.dsub];
        let d = |c: usize| l2(piece, &f.pq.centres[(s * f.pq.ks + c) * f.pq.dsub..][..f.pq.dsub]);
        assert!((0..f.pq.ks).all(|o| d(c as usize) <= d(o) + 1e-6));
    }
}

#[test]
fn more_bytes_per_vector_means_less_error() {
    let f = fx();
    let err = |m: usize| {
        let pq = Pq::train(&f.data, m, 64, 5, 7);
        (0..500).map(|i| l2(f.data.row(i), &pq.decode(&pq.encode(f.data.row(i)))) as f64).sum::<f64>() / 500.0
    };
    let (e2, e4, e8) = (err(2), err(4), err(8));
    assert!(e2 > e4 && e4 > e8, "{e2} {e4} {e8}");
}

// ---- the disk index -----------------------------------------------------------------------------------------------------------------

fn index(f: &Fx, layout: Layout) -> DiskIndex {
    DiskIndex::new(&f.data, &f.g12, f.pq.clone(), layout)
}

#[test]
fn records_round_trip_through_the_sectors() {
    let f = fx();
    let ix = index(f, Layout::Identity);
    assert_eq!(ix.per_sector, SECTOR / (4 * DIM + 4 + 4 * R));
    assert_eq!(ix.disk_bytes() % SECTOR, 0);
    for i in (0..N).step_by(37) {
        let (v, nb) = ix.record(i as u32);
        assert_eq!(v, f.data.row(i));
        assert_eq!(nb, f.g12.nbrs[i]);
    }
    let bfs = index(f, Layout::Bfs);
    for i in (0..N).step_by(37) {
        let (v, nb) = bfs.record(i as u32);
        assert_eq!(v, f.data.row(i));
        assert_eq!(nb, f.g12.nbrs[i]);
    }
}

#[test]
fn ram_holds_only_the_codes() {
    let f = fx();
    assert_eq!(index(f, Layout::Identity).ram_bytes(), N * 8);
}

#[test]
fn disk_search_returns_sorted_exact_distances_and_high_recall() {
    let f = fx();
    let ix = index(f, Layout::Identity);
    for qi in 0..20 {
        let q = f.qs.row(qi);
        let a = ix.search(q, 10, 64, 4);
        assert_eq!(a.ids.len(), 10);
        let d: Vec<f32> = a.ids.iter().map(|&i| l2(q, f.data.row(i as usize))).collect();
        assert!(d.windows(2).all(|w| w[0] <= w[1]), "the answer is ranked by exact distance");
        let mut s = a.ids.clone();
        s.sort();
        s.dedup();
        assert_eq!(s.len(), 10);
    }
    assert!(disk_recall(f, &ix, 64, 4) > 0.95, "{}", disk_recall(f, &ix, 64, 4));
}

#[test]
fn re_ranking_with_the_full_vectors_beats_ranking_by_codes() {
    let f = fx();
    let ix = index(f, Layout::Identity);
    let codes: f64 = f.truth.iter().enumerate().map(|(qi, t)| recall(t, &ix.search_codes_only(f.qs.row(qi), 10, 40, 4).ids)).sum::<f64>() / f.truth.len() as f64;
    let full = disk_recall(f, &ix, 40, 4);
    assert!(full > codes + 0.02, "re-ranked {full} vs codes only {codes}");
}

#[test]
fn io_counts_follow_the_batching() {
    let f = fx();
    let ix = index(f, Layout::Identity);
    for qi in 0..30 {
        let q = f.qs.row(qi);
        let one = ix.search(q, 10, 40, 1).stats;
        assert_eq!(one.sector_reads, one.expanded, "one node per round, one sector per node");
        assert_eq!(one.round_trips, one.expanded);
        let four = ix.search(q, 10, 40, 4).stats;
        assert!(four.sector_reads <= four.expanded);
        assert!(four.round_trips <= four.expanded);
        assert!(four.round_trips * 4 >= four.expanded, "at most 4 nodes per round");
        assert!(four.round_trips < one.round_trips, "batching shortens the dependent chain of reads");
    }
}

#[test]
fn a_wider_beam_trades_reads_for_round_trips() {
    let f = fx();
    let ix = index(f, Layout::Identity);
    let tot = |w: usize| {
        let (mut reads, mut trips) = (0u64, 0u64);
        for qi in 0..f.qs.n {
            let s = ix.search(f.qs.row(qi), 10, 40, w).stats;
            reads += s.sector_reads;
            trips += s.round_trips;
        }
        (reads, trips)
    };
    let (r1, t1) = tot(1);
    let (r8, t8) = tot(8);
    assert!(t8 * 3 < t1, "round trips: {t8} vs {t1}");
    assert!(r8 > r1, "a wide beam expands nodes that a narrow one would have skipped: {r8} vs {r1}");
    assert!((disk_recall(f, &ix, 40, 8) - disk_recall(f, &ix, 40, 1)).abs() < 0.05);
}

#[test]
fn two_wanted_nodes_in_one_sector_cost_one_read() {
    let f = fx();
    let ix = index(f, Layout::Bfs);
    let (mut reads, mut expanded) = (0, 0);
    for qi in 0..f.qs.n {
        let s = ix.search(f.qs.row(qi), 10, 40, 8).stats;
        reads += s.sector_reads;
        expanded += s.expanded;
    }
    assert!(reads < expanded, "{reads} reads for {expanded} expansions");
}

#[test]
fn bfs_layout_reads_fewer_sectors_and_gives_identical_answers() {
    let f = fx();
    let (a, b) = (index(f, Layout::Identity), index(f, Layout::Bfs));
    let (mut ra, mut rb) = (0, 0);
    for qi in 0..f.qs.n {
        let q = f.qs.row(qi);
        let (x, y) = (a.search(q, 10, 40, 4), b.search(q, 10, 40, 4));
        assert_eq!(x.ids, y.ids, "layout is physical only");
        ra += x.stats.sector_reads;
        rb += y.stats.sector_reads;
    }
    assert!(rb < ra, "{rb} vs {ra}");
}

#[test]
fn the_hot_cache_saves_reads_and_never_changes_an_answer() {
    let f = fx();
    let mut ix = index(f, Layout::Identity);
    let base: Vec<_> = (0..f.qs.n).map(|qi| ix.search(f.qs.row(qi), 10, 40, 4)).collect();
    let base_reads: u64 = base.iter().map(|a| a.stats.sector_reads).sum();
    let mut last = base_reads;
    for depth in 0..=2 {
        ix.set_cache(depth);
        let with: Vec<_> = (0..f.qs.n).map(|qi| ix.search(f.qs.row(qi), 10, 40, 4)).collect();
        for (a, b) in base.iter().zip(&with) {
            assert_eq!(a.ids, b.ids);
            assert_eq!(a.stats.expanded, b.stats.expanded);
            assert_eq!(b.stats.cache_hits + (b.stats.expanded - b.stats.cache_hits), b.stats.expanded);
        }
        let reads: u64 = with.iter().map(|a| a.stats.sector_reads).sum();
        assert!(reads < last, "depth {depth}: {reads} reads after {last}");
        last = reads;
        assert!(with.iter().all(|a| a.stats.cache_hits > 0));
    }
    assert!(ix.cache_nodes() > 1);
    assert!(ix.ram_bytes() > N * 8, "cached records count against RAM");
}

#[test]
fn the_search_list_never_holds_more_than_l_entries_and_visits_fewer_nodes_than_the_data() {
    let f = fx();
    let q = f.qs.row(0);
    for l in [5usize, 20] {
        let tr = f.g1.search(f.g1.medoid, l, &|x| l2(q, f.data.row(x as usize)));
        assert!(tr.list.len() <= l, "list of {} for l = {l}", tr.list.len());
        assert!(tr.list.windows(2).all(|w| w[0].0 <= w[1].0), "list stays sorted by distance");
        assert!(tr.visited.len() < N / 2, "a small list stops long before the whole data set is visited: {}", tr.visited.len());
    }
}
