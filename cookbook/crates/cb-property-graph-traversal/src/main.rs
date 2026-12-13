use property_graph_traversal::bfs::*;
use property_graph_traversal::generate::*;
use property_graph_traversal::graph::*;
use property_graph_traversal::paths::*;
use property_graph_traversal::triangles::*;
use std::time::Instant;

fn main() {
    // KNOWS = 0, LIKES = 1, WORKS_AT = 2. A preferential-attachment graph: a few hubs, a long tail.
    let n = 200_000;
    let edges = preferential(n, 5, 3, 42);
    let g = Graph::undirected(n, vec![0; n], &edges);
    let maxdeg = (0..n as V).map(|v| g.out.degree(v)).max().unwrap();
    println!("graph: {} vertices, {} directed adjacency entries (each edge both ways), highest degree {maxdeg}\n", n, g.out.edges());

    println!("== 1. Typed adjacency: friends of friends over one relationship type ==");
    let big_hub = (0..n as V).max_by_key(|&v| g.out.degree(v)).unwrap();
    // Two hops by hand: read the typed slice of the start, then the typed slice of each neighbour.
    let (mut typed, mut untyped, mut fof) = (0u64, 0u64, 0usize);
    for e1 in g.out.typed_range(big_hub, 0) {
        let f = g.out.dst[e1];
        typed += g.out.typed_range(f, 0).len() as u64;
        fof += g.out.typed_range(f, 0).len();
        untyped += g.out.degree(f) as u64; // what a scan-and-filter expand reads: every type, then discards the others
    }
    println!("the biggest hub has {} KNOWS edges and {} edges in all", g.out.typed_range(big_hub, 0).len(), g.out.degree(big_hub));
    println!("KNOWS-of-KNOWS from it: {fof} paths; reading only typed slices touches {typed} entries, scan-and-filter touches {untyped}");
    assert!(typed < untyped);
    let (d_all, s_all) = bfs_top_down(&g.out, big_hub, None);
    let (d_one, s_one) = bfs_top_down(&g.out, big_hub, Some(0));
    let reach = |d: &[u32], k: u32| d.iter().filter(|&&x| x != NONE && x <= k).count();
    println!("within 2 hops: {} vertices over any type, {} over KNOWS only", reach(&d_all, 2), reach(&d_one, 2));
    println!("a whole-graph BFS reads {} entries untyped and {} when only KNOWS is followed", s_all.edges_examined, s_one.edges_examined);
    assert!(s_one.edges_examined < s_all.edges_examined);

    println!("\n== 2. Top-down versus direction-optimising BFS ==");
    let t = Instant::now();
    let (d1, a) = bfs_top_down(&g.out, big_hub, None);
    let t1 = t.elapsed();
    let t = Instant::now();
    let (d2, b) = bfs_hybrid(&g.out, &g.inn, big_hub, 14, 24);
    let t2 = t.elapsed();
    assert_eq!(d1, d2);
    println!("{:<14} {:>12} {:>14} {:>8} {:>10}", "", "edges read", "vertices seen", "levels", "time");
    println!("{:<14} {:>12} {:>14} {:>8} {:>9.1?}", "top-down", a.edges_examined, "-", a.levels, t1);
    println!("{:<14} {:>12} {:>14} {:>8} {:>9.1?}  ({} levels bottom-up)", "hybrid", b.edges_examined, b.vertices_scanned, b.levels, t2, b.bottom_up_levels);
    assert!(b.edges_examined < a.edges_examined);

    println!("\n== 3. Shortest path between two people ==");
    let mut r = Rng(9);
    let (mut uni, mut bi, mut hops) = (0u64, 0u64, 0usize);
    for _ in 0..30 {
        let (s, t) = (r.below(n as u64) as V, r.below(n as u64) as V);
        let (d, st) = bfs_top_down(&g.out, s, None);
        uni += st.edges_examined;
        let (p, e) = shortest_path_bidir(&g.out, &g.inn, s, t);
        bi += e;
        assert_eq!(p.as_ref().map(|p| p.len() as u32 - 1).unwrap_or(NONE), d[t as usize]);
        hops += p.map(|p| p.len() - 1).unwrap_or(0);
    }
    println!("30 random pairs, mean {:.1} hops: a full one-sided BFS reads {} entries each, bidirectional reads {} each ({:.0}x fewer)", hops as f64 / 30.0, uni / 30, bi / 30, uni as f64 / bi as f64);

    println!("\n== 4. What does (a)-[*1..L]->(b) mean? ==");
    let e = |s, d| Edge { src: s, dst: d, ty: 0, w: 1 };
    // 0 -> 1 -> 2 -> 0 is a cycle; 0 -> 2 is a chord; 2 -> 3 leaves it.
    let small = Graph::build(4, vec![0; 4], &[e(0, 1), e(1, 2), e(2, 0), e(0, 2), e(2, 3)]);
    println!("{:>4} {:>8} {:>8} {:>8}", "len", "walks", "trails", "simple");
    for l in 1..=8 {
        let c = |s| count_paths(&small.out, 0, l, l, s, None);
        println!("{l:>4} {:>8} {:>8} {:>8}", c(Semantics::Walk), c(Semantics::Trail), c(Semantics::Simple));
    }
    let dense = {
        let mut ed = vec![];
        for a in 0..8u32 {
            for b in 0..8u32 {
                if a != b {
                    ed.push(e(a, b));
                }
            }
        }
        Graph::build(8, vec![0; 8], &ed)
    };
    let t = Instant::now();
    let walks = count_paths(&dense.out, 0, 1, 7, Semantics::Walk, None);
    let tw = t.elapsed();
    let t = Instant::now();
    let simple = count_paths(&dense.out, 0, 1, 7, Semantics::Simple, None);
    let ts = t.elapsed();
    let t = Instant::now();
    let trails = count_paths(&dense.out, 0, 1, 7, Semantics::Trail, None);
    let tt = t.elapsed();
    println!("complete graph on 8 vertices, lengths 1 to 7: {walks} walks in {tw:.1?}, {simple} simple paths in {ts:.1?}, {trails} trails in {tt:.1?}");

    println!("\n== 5. Flat rows versus factorised counts ==");
    let (layers, w) = (6, 10);
    let mut ed = vec![];
    for l in 0..layers - 1 {
        for a in 0..w {
            for b in 0..w {
                ed.push(e((l * w + a) as V, ((l + 1) * w + b) as V));
            }
        }
    }
    let lg = Graph::build(layers * w, vec![0; layers * w], &ed);
    let start: Vec<V> = (0..w as V).collect();
    let steps = vec![Step { ty: None, dir: Dir::Out }; layers - 1];
    let (c1, p1) = chain_flat(&lg, &start, &steps);
    let (c2, p2) = chain_factorized(&lg, &start, &steps);
    assert_eq!(c1, c2);
    println!("{layers} layers of {w}, a 5-hop chain: {c1} matches; flat peaks at {p1} rows, factorised at {p2} entries");

    println!("\n== 6. Triangles: binary join plan versus intersection plan ==");
    println!("{:<34} {:>10} {:>14} {:>14}", "", "triangles", "wedges built", "comparisons");
    let (hn, he) = hub(2000);
    let ha = Adj::from_edges(hn, &he);
    let (bj, wc, bd) = (triangles_binary_join(&ha), triangles_wcoj(&ha, Intersect::Adaptive), triangles_binary_join(&ha.by_degree()));
    println!("{:<34} {:>10} {:>14} {:>14}", "hub of 2000 leaves, binary join", bj.triangles, bj.intermediate, bj.comparisons);
    println!("{:<34} {:>10} {:>14} {:>14}", "  same, vertices ordered by degree", bd.triangles, bd.intermediate, bd.comparisons);
    println!("{:<34} {:>10} {:>14} {:>14}", "  intersection plan", wc.triangles, 0, wc.comparisons);
    assert!(bj.intermediate > 100 * wc.comparisons / 20);
    let pa = Adj::from_edges(n, &edges);
    let t = Instant::now();
    let bj = triangles_binary_join(&pa);
    let tb = t.elapsed();
    let pr = pa.by_degree(); // the renumbering is built once and not timed
    let t = Instant::now();
    let bd2 = triangles_binary_join(&pr);
    let tbd = t.elapsed();
    let t = Instant::now();
    let w1 = triangles_wcoj(&pa, Intersect::Merge);
    let tm = t.elapsed();
    let t = Instant::now();
    let w2 = triangles_wcoj(&pr, Intersect::Adaptive);
    let ta = t.elapsed();
    assert!(bd2.triangles == bj.triangles && bj.triangles == w1.triangles && w1.triangles == w2.triangles);
    println!("{:<34} {:>10} {:>14} {:>14}  {tb:.1?}", "social graph, binary join", bj.triangles, bj.intermediate, bj.comparisons);
    println!("{:<34} {:>10} {:>14} {:>14}  {tbd:.1?}", "  binary join, by degree", bd2.triangles, bd2.intermediate, bd2.comparisons);
    println!("{:<34} {:>10} {:>14} {:>14}  {tm:.1?}", "  intersection, merge", w1.triangles, 0, w1.comparisons);
    println!("{:<34} {:>10} {:>14} {:>14}  {ta:.1?}", "  intersection, by degree, adaptive", w2.triangles, 0, w2.comparisons);
    println!("\nall assertions passed");
}
