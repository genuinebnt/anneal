//! RECIPE 6062 (algorithms): problem modeling by reduction: bipartiteness with an odd cycle as proof, weighted interval scheduling and room allocation.
//! LEVEL: advanced
//! Use in: splitting into two conflict-free groups, picking non-overlapping bookings, counting rooms or machines; interview modeling.   Run: cargo run --release --example problem_modeling_reductions_bipartite_and_scheduling
#![allow(dead_code)]
//!
//! Skiena's central advice (The Algorithm Design Manual, ch. 10 "modeling" and the catalog): you rarely invent an
//! algorithm; you RECOGNISE the problem as a known one in disguise and reduce to it. Each section states the reduction,
//! solves it with a small re-implemented classic, and checks against an independent oracle or known answer. The lead
//! file of the set, problem_modeling_reductions.rs, says more.
//!  (d) BIPARTITENESS by BFS 2-colouring, with an ODD CYCLE as the certificate when it fails (a no-answer you can prove).
//!  (e) SCHEDULING: weighted interval scheduling (sort by end, DP + binary search) and room allocation (sweep + heap =
//!      minimum rooms = maximum overlap = interval-graph colouring).
//!
//! COMMON USES: bipartite tests in graph colouring and scheduling conflicts; interval scheduling and room allocation in
//! calendars and register allocation on straight-line code.
//!
//! THE SET: the reductions are split by topic, one file each. Sections keep their letters, so "(c)" means that section, in
//! whichever file holds it:
//!   problem_modeling_reductions                             (a) puzzles as shortest paths: water jugs, 8- and 15-puzzle
//!   problem_modeling_reductions_two_sat_and_assignment      (b) 2-SAT by SCC, (c) assignment: Hungarian and min-cost flow
//!   problem_modeling_reductions_bipartite_and_scheduling    (d) bipartite test with an odd cycle, (e) intervals and rooms
//!   problem_modeling_reductions_steiner_kadane_and_sorting  (f) Steiner tree, (g) Kadane, (h) sorting, the mini catalog
//! The generator a file needs starts at a fixed state: the one the earlier sections leave behind in the full run, so
//! the numbers printed stay as they were before the split.
//!
//! Read: The Algorithm Design Manual (Skiena), chapter 10 "How to Design Algorithms" / "Modeling", the war stories, and the catalog of algorithmic problems (Part II)

use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashSet, VecDeque};

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
}

// ================================================================= (d) bipartite + odd cycle certificate
enum Bip {
    Colors(Vec<u8>),
    OddCycle(Vec<usize>),
}
fn bipartite(adj: &[Vec<usize>]) -> Bip {
    let n = adj.len();
    let (mut color, mut parent, mut depth) = (vec![2u8; n], vec![usize::MAX; n], vec![0usize; n]);
    for s in 0..n {
        if color[s] != 2 {
            continue;
        }
        color[s] = 0;
        let mut q = VecDeque::from([s]);
        while let Some(u) = q.pop_front() {
            for &v in &adj[u] {
                if color[v] == 2 {
                    color[v] = 1 - color[u];
                    parent[v] = u;
                    depth[v] = depth[u] + 1;
                    q.push_back(v);
                } else if color[v] == color[u] {
                    // same colour across an edge: climb both to the LCA; tree path + this edge is an odd cycle
                    let (mut a, mut b) = (u, v);
                    let (mut left, mut right) = (vec![a], vec![b]);
                    while a != b {
                        if depth[a] >= depth[b] {
                            a = parent[a];
                            left.push(a);
                        } else {
                            b = parent[b];
                            right.push(b);
                        }
                    }
                    right.pop(); // lca already in `left`
                    right.reverse();
                    left.extend(right);
                    return Bip::OddCycle(left);
                }
            }
        }
    }
    Bip::Colors(color)
}
fn brute_bipartite(n: usize, edges: &[(usize, usize)]) -> bool {
    (0u32..1 << n).any(|m| edges.iter().all(|&(a, b)| (m >> a & 1) != (m >> b & 1)))
}

// ================================================================= (e) scheduling
/// Intervals (start, end, weight), compatible when end <= start of the next. Maximum total weight.
fn weighted_intervals(iv: &[(u32, u32, u64)]) -> u64 {
    let mut v = iv.to_vec();
    v.sort_by_key(|x| x.1);
    let ends: Vec<u32> = v.iter().map(|x| x.1).collect();
    let mut dp = vec![0u64; v.len() + 1];
    for i in 0..v.len() {
        let p = ends.partition_point(|&e| e <= v[i].0); // intervals 0..p end before this one starts
        dp[i + 1] = dp[i].max(v[i].2 + dp[p.min(i)]);
    }
    dp[v.len()]
}
fn brute_intervals(iv: &[(u32, u32, u64)]) -> u64 {
    let mut best = 0;
    for m in 0u32..1 << iv.len() {
        let pick: Vec<_> = (0..iv.len())
            .filter(|&i| m >> i & 1 == 1)
            .map(|i| iv[i])
            .collect();
        let ok = pick
            .iter()
            .enumerate()
            .all(|(i, a)| pick[i + 1..].iter().all(|b| a.1 <= b.0 || b.1 <= a.0));
        if ok {
            best = best.max(pick.iter().map(|x| x.2).sum());
        }
    }
    best
}
/// Greedy room allocation: rooms[i] for each interval, and the room count.
fn allocate_rooms(iv: &[(u32, u32)]) -> (Vec<usize>, usize) {
    let mut order: Vec<usize> = (0..iv.len()).collect();
    order.sort_by_key(|&i| iv[i].0);
    let (mut heap, mut room, mut count) = (BinaryHeap::new(), vec![0; iv.len()], 0);
    for i in order {
        let r = match heap.peek() {
            Some(&Reverse((end, r))) if end <= iv[i].0 => {
                heap.pop();
                r
            }
            _ => {
                count += 1;
                count - 1
            }
        };
        room[i] = r;
        heap.push(Reverse((iv[i].1, r)));
    }
    (room, count)
}

fn main() {
    // A fixed starting state: the one the earlier sections leave behind in the full run,
    // so the printed numbers stay as they were.
    let mut rng = Rng(0xc36b_7123_47fc_2230);

    // ---- (d) bipartite
    let (mut yes, mut no) = (0, 0);
    for _ in 0..400 {
        let n = 2 + rng.below(9) as usize;
        let m = rng.below(n as u64 + 4) as usize;
        let mut edges = vec![];
        for _ in 0..m {
            let (a, b) = (rng.below(n as u64) as usize, rng.below(n as u64) as usize);
            if a != b {
                edges.push((a, b));
            }
        }
        let mut adj = vec![vec![]; n];
        for &(a, b) in &edges {
            adj[a].push(b);
            adj[b].push(a);
        }
        let truth = brute_bipartite(n, &edges);
        match bipartite(&adj) {
            Bip::Colors(c) => {
                assert!(truth);
                assert!(edges.iter().all(|&(a, b)| c[a] != c[b]));
                yes += 1;
            }
            Bip::OddCycle(cyc) => {
                assert!(!truth);
                assert!(cyc.len() % 2 == 1 && cyc.len() >= 3, "cycle {cyc:?}");
                let uniq: HashSet<_> = cyc.iter().collect();
                assert_eq!(uniq.len(), cyc.len());
                for i in 0..cyc.len() {
                    assert!(
                        adj[cyc[i]].contains(&cyc[(i + 1) % cyc.len()]),
                        "not a cycle: {cyc:?}"
                    );
                }
                no += 1;
            }
        }
    }
    println!(
        "== (d) bipartite test: 400 random graphs vs brute-force 2-colouring ({yes} bipartite, {no} with a verified odd-cycle certificate)"
    );
    assert!(yes > 20 && no > 20);

    // ---- (e) scheduling
    for _ in 0..300 {
        let n = 1 + rng.below(12) as usize;
        let iv: Vec<(u32, u32, u64)> = (0..n)
            .map(|_| {
                let s = rng.below(30) as u32;
                (s, s + 1 + rng.below(10) as u32, 1 + rng.below(50))
            })
            .collect();
        assert_eq!(weighted_intervals(&iv), brute_intervals(&iv), "{iv:?}");
    }
    let mut max_rooms = 0;
    for _ in 0..300 {
        let n = 1 + rng.below(60) as usize;
        let iv: Vec<(u32, u32)> = (0..n)
            .map(|_| {
                let s = rng.below(100) as u32;
                (s, s + 1 + rng.below(20) as u32)
            })
            .collect();
        let (room, count) = allocate_rooms(&iv);
        let overlap = (0..120u32)
            .map(|t| iv.iter().filter(|x| x.0 <= t && t < x.1).count())
            .max()
            .unwrap();
        assert_eq!(
            count, overlap,
            "rooms = max overlap (interval graphs are perfect)"
        );
        for i in 0..n {
            for j in i + 1..n {
                if room[i] == room[j] {
                    assert!(
                        iv[i].1 <= iv[j].0 || iv[j].1 <= iv[i].0,
                        "double-booked room"
                    );
                }
            }
        }
        max_rooms = max_rooms.max(count);
    }
    println!(
        "== (e) weighted interval scheduling == brute force (300 cases); room allocation == max overlap (300 cases, up to {max_rooms} rooms)"
    );
    println!("all bipartite and scheduling reductions verified");
}
