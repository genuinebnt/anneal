use property_graph_traversal::bfs::*;
use property_graph_traversal::generate::*;
use property_graph_traversal::graph::*;
use property_graph_traversal::paths::*;
use property_graph_traversal::triangles::*;
use std::collections::VecDeque;

fn labels(n: usize) -> Vec<u8> {
    vec![0; n]
}

/// Reference adjacency: for each vertex, (dst, type, weight, edge id in CSR order is not needed here).
fn adj_list(n: usize, edges: &[Edge]) -> Vec<Vec<Edge>> {
    let mut a = vec![vec![]; n];
    for e in edges {
        a[e.src as usize].push(*e);
    }
    a
}

fn ref_bfs(n: usize, edges: &[Edge], s: V, ty: Option<u8>) -> Vec<u32> {
    let a = adj_list(n, edges);
    let mut d = vec![NONE; n];
    let mut q = VecDeque::new();
    d[s as usize] = 0;
    q.push_back(s);
    while let Some(u) = q.pop_front() {
        for e in &a[u as usize] {
            if ty.is_none_or(|t| t == e.ty) && d[e.dst as usize] == NONE {
                d[e.dst as usize] = d[u as usize] + 1;
                q.push_back(e.dst);
            }
        }
    }
    d
}

fn ref_bellman_ford(n: usize, edges: &[Edge], s: V) -> Vec<u64> {
    let mut d = vec![u64::MAX; n];
    d[s as usize] = 0;
    for _ in 0..n {
        for e in edges {
            if d[e.src as usize] != u64::MAX && d[e.src as usize] + (e.w as u64) < d[e.dst as usize] {
                d[e.dst as usize] = d[e.src as usize] + e.w as u64;
            }
        }
    }
    d
}

/// Count paths by walking the edge list directly, with a different structure from the engine (a Vec<Vec<Edge>> and a stack of used
/// edge indexes), so a shared bug would have to be written twice.
fn ref_count(n: usize, edges: &[Edge], s: V, min: u32, max: u32, sem: Semantics, ty: Option<u8>) -> u64 {
    #[allow(clippy::too_many_arguments)]
    fn go(a: &[Vec<(usize, Edge)>], u: V, depth: u32, min: u32, max: u32, sem: Semantics, ty: Option<u8>, used_e: &mut Vec<usize>, used_v: &mut Vec<V>) -> u64 {
        let mut c = if depth >= min { 1 } else { 0 };
        if depth == max {
            return c;
        }
        for (id, e) in &a[u as usize] {
            if ty.is_some_and(|t| t != e.ty) {
                continue;
            }
            match sem {
                Semantics::Trail if used_e.contains(id) => continue,
                Semantics::Simple if used_v.contains(&e.dst) => continue,
                _ => {}
            }
            used_e.push(*id);
            used_v.push(e.dst);
            c += go(a, e.dst, depth + 1, min, max, sem, ty, used_e, used_v);
            used_e.pop();
            used_v.pop();
        }
        c
    }
    let mut a = vec![vec![]; n];
    for (i, e) in edges.iter().enumerate() {
        a[e.src as usize].push((i, *e));
    }
    go(&a, s, 0, min, max, sem, ty, &mut vec![], &mut vec![s])
}

#[test]
fn csr_layout_and_typed_ranges() {
    let edges = vec![
        Edge { src: 0, dst: 3, ty: 1, w: 1 },
        Edge { src: 0, dst: 2, ty: 0, w: 1 },
        Edge { src: 0, dst: 1, ty: 1, w: 1 },
        Edge { src: 2, dst: 0, ty: 0, w: 1 },
    ];
    let g = Graph::build(4, labels(4), &edges);
    assert_eq!(g.out.off, vec![0, 3, 3, 4, 4]);
    assert_eq!(g.out.neighbors(0), &[2, 1, 3], "sorted by type, then destination");
    assert_eq!(&g.out.dst[g.out.typed_range(0, 1)], &[1, 3]);
    assert_eq!(g.out.typed_range(0, 2).len(), 0);
    assert_eq!(g.out.typed_range(1, 0).len(), 0);
    assert_eq!(g.inn.neighbors(0), &[2]);
    assert_eq!(g.inn.neighbors(3), &[0]);
}

#[test]
fn empty_and_single_vertex_graphs() {
    let g = Graph::build(0, vec![], &[]);
    assert!(bfs_top_down(&g.out, 0, None).0.is_empty());
    assert!(bfs_hybrid(&g.out, &g.inn, 0, 14, 24).0.is_empty());
    assert_eq!(count_paths(&g.out, 0, 0, 3, Semantics::Walk, None), 0);
    let g = Graph::build(1, labels(1), &[Edge { src: 0, dst: 0, ty: 0, w: 3 }]);
    assert_eq!(bfs_top_down(&g.out, 0, None).0, vec![0]);
    // a self-loop: the walk and the trail can take it once, the simple path never
    assert_eq!(count_paths(&g.out, 0, 1, 3, Semantics::Walk, None), 3);
    assert_eq!(count_paths(&g.out, 0, 1, 3, Semantics::Trail, None), 1);
    assert_eq!(count_paths(&g.out, 0, 1, 3, Semantics::Simple, None), 0);
    assert_eq!(shortest_path_bidir(&g.out, &g.inn, 0, 0).0, Some(vec![0]));
}

#[test]
fn bfs_matches_the_reference_typed_and_untyped() {
    for seed in 1..=60u64 {
        let n = 5 + (seed as usize * 3) % 60;
        let edges = random(n, n * 2, 3, seed);
        let g = Graph::build(n, labels(n), &edges);
        for ty in [None, Some(0), Some(2)] {
            assert_eq!(bfs_top_down(&g.out, 0, ty).0, ref_bfs(n, &edges, 0, ty), "seed {seed} ty {ty:?}");
        }
        // the reverse CSR walks the edges backwards: BFS on it equals BFS on the reversed edge list
        let rev: Vec<Edge> = edges.iter().map(|e| Edge { src: e.dst, dst: e.src, ..*e }).collect();
        assert_eq!(bfs_top_down(&g.inn, 0, None).0, ref_bfs(n, &rev, 0, None));
    }
}

#[test]
fn a_typed_expand_reads_only_its_own_edges() {
    let edges = random(300, 3000, 4, 5);
    let g = Graph::build(300, labels(300), &edges);
    let (_, all) = bfs_top_down(&g.out, 0, None);
    let (_, one) = bfs_top_down(&g.out, 0, Some(1));
    assert!(one.edges_examined * 2 < all.edges_examined, "{} vs {}", one.edges_examined, all.edges_examined);
}

#[test]
fn hybrid_bfs_gives_the_same_distances_for_every_threshold() {
    for seed in 1..=40u64 {
        let n = 10 + (seed as usize * 7) % 120;
        let edges = if seed % 2 == 0 { preferential(n, 3, 1, seed) } else { random(n, n * 3, 1, seed) };
        for undirected in [false, true] {
            let g = if undirected { Graph::undirected(n, labels(n), &edges) } else { Graph::build(n, labels(n), &edges) };
            let want = bfs_top_down(&g.out, 0, None).0;
            // alpha 0: never bottom-up. A huge alpha: bottom-up as soon as possible. beta huge: never come back.
            for (alpha, beta) in [(0, 24), (14, 24), (1_000_000, 24), (1_000_000, 1_000_000), (2, 3)] {
                assert_eq!(bfs_hybrid(&g.out, &g.inn, 0, alpha, beta).0, want, "seed {seed} alpha {alpha} beta {beta}");
            }
        }
    }
}

#[test]
fn hybrid_bfs_reads_fewer_edges_on_a_power_law_graph() {
    let n = 20_000;
    let edges = preferential(n, 8, 1, 3);
    let g = Graph::undirected(n, labels(n), &edges);
    let (d1, top) = bfs_top_down(&g.out, 0, None);
    let (d2, hyb) = bfs_hybrid(&g.out, &g.inn, 0, 14, 24);
    assert_eq!(d1, d2);
    assert!(hyb.bottom_up_levels >= 1);
    assert!(hyb.edges_examined * 2 < top.edges_examined, "{} vs {}", hyb.edges_examined, top.edges_examined);
}

fn path_is_valid(edges: &[Edge], p: &[V]) -> bool {
    p.windows(2).all(|w| edges.iter().any(|e| e.src == w[0] && e.dst == w[1]))
}

#[test]
fn bidirectional_search_finds_a_shortest_path_or_none() {
    for seed in 1..=120u64 {
        let n = 4 + (seed as usize * 5) % 80;
        let edges = random(n, n + (seed as usize % 3) * n, 1, seed);
        let g = Graph::build(n, labels(n), &edges);
        let mut r = Rng(seed);
        for _ in 0..6 {
            let (s, t) = (r.below(n as u64) as V, r.below(n as u64) as V);
            let d = ref_bfs(n, &edges, s, None)[t as usize];
            let (p, _) = shortest_path_bidir(&g.out, &g.inn, s, t);
            match p {
                None => assert_eq!(d, NONE, "seed {seed}: {s}->{t} exists at {d}"),
                Some(p) => {
                    assert_eq!((p[0], *p.last().unwrap()), (s, t));
                    assert_eq!(p.len() as u32 - 1, d, "seed {seed}: {s}->{t} {p:?}");
                    assert!(path_is_valid(&edges, &p), "seed {seed}: {p:?}");
                }
            }
        }
    }
}

#[test]
fn bidirectional_search_reads_far_fewer_edges() {
    let n = 30_000;
    let edges = preferential(n, 6, 1, 8);
    let g = Graph::undirected(n, labels(n), &edges);
    let mut r = Rng(4);
    let (mut uni, mut bi) = (0, 0);
    for _ in 0..20 {
        let (s, t) = (r.below(n as u64) as V, r.below(n as u64) as V);
        // one-sided: the whole BFS up to t's level, counted by the engine's own statistics
        let (d, st) = bfs_top_down(&g.out, s, None);
        let _ = d;
        uni += st.edges_examined;
        bi += shortest_path_bidir(&g.out, &g.inn, s, t).1;
    }
    assert!(bi * 4 < uni, "{bi} vs {uni}");
}

#[test]
fn dijkstra_matches_bellman_ford_and_parents_add_up() {
    for seed in 1..=60u64 {
        let n = 3 + (seed as usize * 11) % 50;
        let edges = random(n, n * 3, 1, seed);
        let g = Graph::build(n, labels(n), &edges);
        let (d, parent) = dijkstra(&g.out, 0);
        assert_eq!(d, ref_bellman_ford(n, &edges, 0), "seed {seed}");
        for v in 1..n {
            if d[v] != u64::MAX {
                let p = parent[v];
                let best = edges.iter().filter(|e| e.src == p && e.dst == v as V).map(|e| e.w as u64).min().unwrap();
                assert_eq!(d[p as usize] + best, d[v]);
            }
        }
    }
}

#[test]
fn path_semantics_match_the_reference_and_differ_where_they_should() {
    for seed in 1..=40u64 {
        let n = 3 + (seed as usize) % 6;
        let edges = random(n, n * 2, 2, seed);
        let g = Graph::build(n, labels(n), &edges);
        for sem in [Semantics::Walk, Semantics::Trail, Semantics::Simple] {
            for (min, max, ty) in [(1, 3, None), (0, 4, None), (2, 2, Some(1)), (1, 5, Some(0))] {
                assert_eq!(count_paths(&g.out, 0, min, max, sem, ty), ref_count(n, &edges, 0, min, max, sem, ty), "seed {seed} {sem:?} {min}..{max} {ty:?}");
            }
        }
    }
    // The directed triangle with a chord back: 0->1->2->0 and 0->2. Lengths 1 to 6.
    let edges = vec![
        Edge { src: 0, dst: 1, ty: 0, w: 1 },
        Edge { src: 1, dst: 2, ty: 0, w: 1 },
        Edge { src: 2, dst: 0, ty: 0, w: 1 },
        Edge { src: 0, dst: 2, ty: 0, w: 1 },
    ];
    let g = Graph::build(3, labels(3), &edges);
    let w = count_paths(&g.out, 0, 6, 6, Semantics::Walk, None);
    let t = count_paths(&g.out, 0, 6, 6, Semantics::Trail, None);
    let s = count_paths(&g.out, 0, 6, 6, Semantics::Simple, None);
    assert!(w > t && t >= s && s == 0, "{w} {t} {s}");
}

#[test]
fn simple_paths_in_a_complete_graph_have_a_closed_form() {
    // K5 directed both ways: from a vertex, the simple paths of length L number 4*3*...*(5-L).
    let mut edges = vec![];
    for a in 0..5 {
        for b in 0..5 {
            if a != b {
                edges.push(Edge { src: a, dst: b, ty: 0, w: 1 });
            }
        }
    }
    let g = Graph::build(5, labels(5), &edges);
    for (len, want) in [(1u32, 4u64), (2, 12), (3, 24), (4, 24), (5, 0)] {
        assert_eq!(count_paths(&g.out, 0, len, len, Semantics::Simple, None), want, "length {len}");
    }
    assert_eq!(count_paths(&g.out, 0, 3, 3, Semantics::Walk, None), 4 * 4 * 4);
}

#[test]
fn walk_endpoints_are_the_set_of_vertices_with_a_walk() {
    for seed in 1..=40u64 {
        let n = 4 + (seed as usize) % 12;
        let edges = random(n, n * 2, 2, seed);
        let g = Graph::build(n, labels(n), &edges);
        for (min, max) in [(1, 3), (0, 2), (2, 4)] {
            let got = reachable_by_walk(&g.out, 0, min, max, None);
            let want: Vec<V> = (0..n as V)
                .filter(|&t| {
                    // a walk to t of length l exists iff some single-target count is positive: restrict the edge list
                    (min..=max).any(|l| walks_to(n, &edges, 0, t, l) > 0)
                })
                .collect();
            assert_eq!(got, want, "seed {seed} {min}..{max}");
        }
    }
}

fn walks_to(n: usize, edges: &[Edge], s: V, t: V, len: u32) -> u64 {
    let mut cur = vec![0u64; n];
    cur[s as usize] = 1;
    for _ in 0..len {
        let mut next = vec![0u64; n];
        for e in edges {
            next[e.dst as usize] += cur[e.src as usize];
        }
        cur = next;
    }
    cur[t as usize]
}

#[test]
fn chain_patterns_count_the_same_flat_and_factorised() {
    for seed in 1..=30u64 {
        let n = 20 + seed as usize;
        let edges = random(n, n * 4, 3, seed);
        let g = Graph::build(n, labels(n), &edges);
        let start: Vec<V> = (0..n as V).collect();
        let steps = [
            Step { ty: Some(0), dir: Dir::Out },
            Step { ty: Some(1), dir: Dir::In },
            Step { ty: None, dir: Dir::Out },
        ];
        let (a, flat_peak) = chain_flat(&g, &start, &steps);
        let (b, fact_peak) = chain_factorized(&g, &start, &steps);
        assert_eq!(a, b, "seed {seed}");
        assert!(fact_peak <= n && fact_peak <= flat_peak.max(n));
    }
    // hand check: 0->1, 0->2, 1->3, 2->3 and the pattern (a)-->(b)-->(c): two matches, both ending at 3
    let e = |s, d| Edge { src: s, dst: d, ty: 0, w: 1 };
    let g = Graph::build(4, labels(4), &[e(0, 1), e(0, 2), e(1, 3), e(2, 3)]);
    let two = [Step { ty: None, dir: Dir::Out }; 2];
    assert_eq!(chain_flat(&g, &[0], &two).0, 2);
    assert_eq!(chain_factorized(&g, &[0], &two).0, 2);
}

#[test]
fn factorising_keeps_the_intermediate_result_small() {
    // A layered graph: 6 layers of 30 vertices, every vertex linked to every vertex of the next layer.
    let (layers, w) = (6, 30);
    let mut edges = vec![];
    for l in 0..layers - 1 {
        for a in 0..w {
            for b in 0..w {
                edges.push(Edge { src: (l * w + a) as V, dst: ((l + 1) * w + b) as V, ty: 0, w: 1 });
            }
        }
    }
    let g = Graph::build(layers * w, labels(layers * w), &edges);
    let start: Vec<V> = (0..w as V).collect();
    let steps = vec![Step { ty: None, dir: Dir::Out }; layers - 1];
    let (a, flat_peak) = chain_flat(&g, &start, &steps);
    let (b, fact_peak) = chain_factorized(&g, &start, &steps);
    assert_eq!(a, b);
    assert_eq!(a, (w as u64).pow(layers as u32));
    assert_eq!(flat_peak as u64, a);
    assert!(fact_peak <= 2 * w);
}

#[test]
fn triangle_plans_agree_with_brute_force() {
    for seed in 1..=60u64 {
        let n = 4 + (seed as usize * 3) % 40;
        let edges = random(n, n * 3, 1, seed); // self-loops and parallel edges included
        let adj = Adj::from_edges(n, &edges);
        let want = triangles_brute(&adj);
        assert_eq!(triangles_binary_join(&adj).triangles, want, "seed {seed}");
        for mode in [Intersect::Merge, Intersect::Gallop, Intersect::Adaptive] {
            assert_eq!(triangles_wcoj(&adj, mode).triangles, want, "seed {seed} {mode:?}");
            assert_eq!(triangles_wcoj(&adj.by_degree(), mode).triangles, want, "seed {seed} {mode:?} reordered");
        }
    }
}

#[test]
fn intersections_agree_on_every_shape_of_list() {
    let mut r = Rng(17);
    for _ in 0..500 {
        let mk = |r: &mut Rng, len: u64| {
            let mut v: Vec<V> = (0..len).map(|_| r.below(60) as V).collect();
            v.sort_unstable();
            v.dedup();
            v
        };
        let (la, lb) = (r.below(40), r.below(40));
        let (a, b) = (mk(&mut r, la), mk(&mut r, lb));
        let want = a.iter().filter(|x| b.contains(x)).count() as u64;
        for mode in [Intersect::Merge, Intersect::Gallop, Intersect::Adaptive] {
            assert_eq!(intersect_count(&a, &b, mode, &mut 0), want, "{a:?} {b:?} {mode:?}");
        }
    }
    // a 3-element list against a 100,000-element one is where galloping pays
    let big: Vec<V> = (0..100_000).map(|x| x * 2).collect();
    let small = vec![10, 5001, 199_998];
    let (mut m, mut g) = (0, 0);
    assert_eq!(intersect_count(&small, &big, Intersect::Merge, &mut m), 2);
    assert_eq!(intersect_count(&small, &big, Intersect::Gallop, &mut g), 2);
    assert!(g * 100 < m, "{g} vs {m}");
}

#[test]
fn the_hub_instance_breaks_the_binary_plan_and_not_the_intersection_plan() {
    let k = 2000;
    let (n, edges) = hub(k);
    let adj = Adj::from_edges(n, &edges);
    let bj = triangles_binary_join(&adj);
    let wc = triangles_wcoj(&adj, Intersect::Adaptive);
    assert_eq!(bj.triangles, (k / 2) as u64);
    assert_eq!(wc.triangles, bj.triangles);
    assert!(bj.intermediate >= (k as u64 / 2).pow(2), "{} wedges", bj.intermediate);
    assert!(wc.comparisons * 20 < bj.intermediate, "{} vs {}", wc.comparisons, bj.intermediate);
    // putting the hub last by degree also removes the wedges from the binary plan
    let ordered = triangles_binary_join(&adj.by_degree());
    assert_eq!(ordered.triangles, bj.triangles);
    assert!(ordered.intermediate * 100 < bj.intermediate);
}

#[test]
fn bidirectional_search_picks_the_best_meeting_of_a_level() {
    // Many small dense graphs: when one level reaches the other side's visited set along several edges, the lengths differ and the
    // shortest must win, not the first edge scanned.
    let mut r = Rng(99);
    for trial in 0..3000u64 {
        let n = 6 + r.below(14) as usize;
        let m = n + r.below(3 * n as u64) as usize;
        let edges = random(n, m, 1, 1000 + trial);
        let g = Graph::build(n, labels(n), &edges);
        let (s, t) = (r.below(n as u64) as V, r.below(n as u64) as V);
        let d = ref_bfs(n, &edges, s, None)[t as usize];
        let got = shortest_path_bidir(&g.out, &g.inn, s, t).0.map(|p| p.len() as u32 - 1).unwrap_or(NONE);
        assert_eq!(got, d, "trial {trial}: {s}->{t}");
    }
}
