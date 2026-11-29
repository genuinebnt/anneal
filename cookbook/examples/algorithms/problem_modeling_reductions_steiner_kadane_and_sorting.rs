//! RECIPE 6063 (algorithms): problem modeling by reduction: Steiner trees, Kadane in one and two dimensions, reductions to sorting, and a mini catalog.
//! LEVEL: advanced
//! Use in: connecting points cheaply, best contiguous blocks, duplicate and closest-pair questions; recognising a problem from its shape.   Run: cargo run --release --example problem_modeling_reductions_steiner_kadane_and_sorting
#![allow(dead_code)]
//!
//! Skiena's central advice (The Algorithm Design Manual, ch. 10 "modeling" and the catalog): you rarely invent an
//! algorithm; you RECOGNISE the problem as a known one in disguise and reduce to it. Each section states the reduction,
//! solves it with a small re-implemented classic, and checks against an independent oracle or known answer. The lead
//! file of the set, problem_modeling_reductions.rs, says more.
//!  (f) STEINER TREE: the metric-closure MST heuristic (2-approximation, bound 2(1 - 1/t)) against exact Dreyfus-Wagner DP.
//!  (g) MAXIMUM SUBARRAY (Kadane) and its 2-D version by REDUCTION: fix a pair of rows, collapse columns, run Kadane.
//!  (h) REDUCE TO SORTING: element uniqueness, closest pair on a line, anagram groups.
//!  Finally a mini catalog for the whole set: "if you see X, think Y".
//!
//! COMMON USES: Steiner trees in network and VLSI routing; Kadane in signal and time-series analysis and the 2-D form in
//! image processing; sorting as the first step of duplicate detection and grouping.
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
//! Read: The Art of Computer Programming Vol 3 (Sorting and Searching), 5 "Sorting" (everything that sorts as a subroutine)
//! Read: https://en.wikipedia.org/wiki/Steiner_tree_problem

use std::collections::{HashMap, HashSet};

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

// ================================================================= (f) Steiner tree
const INF: u64 = u64::MAX / 4;
#[allow(clippy::needless_range_loop)] // the loops follow the indices of the recurrence
fn floyd(n: usize, edges: &[(usize, usize, u64)]) -> Vec<Vec<u64>> {
    let mut d = vec![vec![INF; n]; n];
    for i in 0..n {
        d[i][i] = 0;
    }
    for &(a, b, w) in edges {
        d[a][b] = d[a][b].min(w);
        d[b][a] = d[b][a].min(w);
    }
    for k in 0..n {
        for i in 0..n {
            for j in 0..n {
                d[i][j] = d[i][j].min(d[i][k] + d[k][j]);
            }
        }
    }
    d
}
/// Exact minimum Steiner tree cost by Dreyfus-Wagner on the metric closure: O(3^t n + 2^t n^2).
fn steiner_exact(d: &[Vec<u64>], term: &[usize]) -> u64 {
    let (n, t) = (d.len(), term.len());
    let mut dp = vec![vec![INF; n]; 1 << t];
    for (i, &ti) in term.iter().enumerate() {
        dp[1 << i] = d[ti].clone();
    }
    for mask in 1usize..1 << t {
        if mask.count_ones() < 2 {
            continue;
        }
        let mut comb = vec![INF; n];
        let mut sub = (mask - 1) & mask;
        while sub > 0 {
            for v in 0..n {
                comb[v] = comb[v].min(dp[sub][v] + dp[mask ^ sub][v]);
            }
            sub = (sub - 1) & mask;
        }
        for v in 0..n {
            dp[mask][v] = (0..n).map(|u| comb[u] + d[u][v]).min().unwrap();
        }
    }
    dp[(1 << t) - 1][term[0]]
}
/// 2-approximation: MST (Prim) over the terminals under the shortest-path metric.
fn steiner_mst_heuristic(d: &[Vec<u64>], term: &[usize]) -> u64 {
    let t = term.len();
    let (mut in_tree, mut key, mut total) = (vec![false; t], vec![INF; t], 0);
    key[0] = 0;
    for _ in 0..t {
        let u = (0..t)
            .filter(|&i| !in_tree[i])
            .min_by_key(|&i| key[i])
            .unwrap();
        in_tree[u] = true;
        total += key[u];
        for v in 0..t {
            if !in_tree[v] {
                key[v] = key[v].min(d[term[u]][term[v]]);
            }
        }
    }
    total
}

// ================================================================= (g) Kadane
/// Maximum non-empty subarray: (sum, start, end inclusive).
#[allow(clippy::needless_range_loop)] // the loops follow the indices of the recurrence
fn kadane(a: &[i64]) -> (i64, usize, usize) {
    let (mut best, mut cur, mut start) = ((a[0], 0, 0), a[0], 0);
    for i in 1..a.len() {
        if cur < 0 {
            cur = a[i];
            start = i;
        } else {
            cur += a[i];
        }
        if cur > best.0 {
            best = (cur, start, i);
        }
    }
    best
}
/// Maximum-sum rectangle: fix top and bottom rows, collapse each column to a sum, and the rest is 1-D Kadane.
#[allow(clippy::needless_range_loop)] // the loops follow the indices of the recurrence
fn max_submatrix(m: &[Vec<i64>]) -> i64 {
    let (r, c) = (m.len(), m[0].len());
    let mut best = i64::MIN;
    for top in 0..r {
        let mut col = vec![0i64; c];
        for bottom in top..r {
            for j in 0..c {
                col[j] += m[bottom][j];
            }
            best = best.max(kadane(&col).0);
        }
    }
    best
}
fn max_submatrix_brute(m: &[Vec<i64>]) -> i64 {
    let (r, c) = (m.len(), m[0].len());
    let mut pre = vec![vec![0i64; c + 1]; r + 1];
    for i in 0..r {
        for j in 0..c {
            pre[i + 1][j + 1] = m[i][j] + pre[i][j + 1] + pre[i + 1][j] - pre[i][j];
        }
    }
    let mut best = i64::MIN;
    for (i0, i1) in (0..r).flat_map(|a| (a + 1..=r).map(move |b| (a, b))) {
        for (j0, j1) in (0..c).flat_map(|a| (a + 1..=c).map(move |b| (a, b))) {
            best = best.max(pre[i1][j1] - pre[i0][j1] - pre[i1][j0] + pre[i0][j0]);
        }
    }
    best
}

fn norm_groups(mut g: Vec<Vec<&str>>) -> Vec<Vec<&str>> {
    g.iter_mut().for_each(|x| x.sort());
    g.sort();
    g
}

fn main() {
    // A fixed starting state: the one the earlier sections leave behind in the full run,
    // so the printed numbers stay as they were.
    let mut rng = Rng(0xebd1_b6f1_50b5_2ffb);

    // ---- (f) Steiner
    let (mut worst, mut exact_hits) = (1.0f64, 0);
    for _ in 0..150 {
        let n = 14;
        let mut edges = vec![];
        for v in 1..n {
            edges.push((v, rng.below(v as u64) as usize, 1 + rng.below(30))); // random spanning tree keeps it connected
        }
        for _ in 0..10 {
            edges.push((
                rng.below(n as u64) as usize,
                rng.below(n as u64) as usize,
                1 + rng.below(30),
            ));
        }
        let d = floyd(n, &edges);
        let t = 2 + rng.below(7) as usize; // 2..=8 terminals
        let mut term: Vec<usize> = vec![];
        while term.len() < t {
            let c = rng.below(n as u64) as usize;
            if !term.contains(&c) {
                term.push(c);
            }
        }
        let (opt, heur) = (steiner_exact(&d, &term), steiner_mst_heuristic(&d, &term));
        assert!(opt <= heur, "heuristic cannot beat the optimum");
        assert!(
            heur * t as u64 <= 2 * opt * (t as u64 - 1),
            "2(1-1/t) bound violated: heur {heur} opt {opt} t {t}"
        );
        worst = worst.max(heur as f64 / opt as f64);
        exact_hits += (heur == opt) as u32;
    }
    println!(
        "== (f) Steiner: MST-on-metric-closure within 2(1-1/t) of Dreyfus-Wagner on 150 graphs; worst ratio {worst:.3}, optimal in {exact_hits}/150"
    );

    // ---- (g) Kadane
    assert_eq!(kadane(&[-2, 1, -3, 4, -1, 2, 1, -5, 4]), (6, 3, 6));
    assert_eq!(kadane(&[-3, -1, -2]), (-1, 1, 1));
    for _ in 0..300 {
        let n = 1 + rng.below(30) as usize;
        let a: Vec<i64> = (0..n).map(|_| rng.below(41) as i64 - 20).collect();
        let (s, l, r) = kadane(&a);
        let brute = (0..n)
            .flat_map(|i| (i..n).map(move |j| (i, j)))
            .map(|(i, j)| a[i..=j].iter().sum::<i64>())
            .max()
            .unwrap();
        assert_eq!(s, brute);
        assert_eq!(a[l..=r].iter().sum::<i64>(), s);
    }
    for _ in 0..200 {
        let (r, c) = (1 + rng.below(8) as usize, 1 + rng.below(8) as usize);
        let m: Vec<Vec<i64>> = (0..r)
            .map(|_| (0..c).map(|_| rng.below(41) as i64 - 20).collect())
            .collect();
        assert_eq!(max_submatrix(&m), max_submatrix_brute(&m));
    }
    println!(
        "== (g) Kadane == O(n^2) brute force; 2-D maximum rectangle (rows pair + Kadane) == O(r^2 c^2) brute force on 200 matrices"
    );

    // ---- (h) reduce to sorting
    for _ in 0..300 {
        let n = rng.below(30) as usize;
        let a: Vec<u32> = (0..n).map(|_| rng.below(40) as u32).collect();
        let mut s = a.clone();
        s.sort();
        let dup_sorted = s.windows(2).any(|w| w[0] == w[1]);
        let dup_hash = a.iter().collect::<HashSet<_>>().len() != a.len();
        assert_eq!(dup_sorted, dup_hash);
        if n >= 2 {
            let closest = s.windows(2).map(|w| w[1] - w[0]).min().unwrap(); // closest pair on a line = adjacent after sorting
            let brute = (0..n)
                .flat_map(|i| (i + 1..n).map(move |j| (i, j)))
                .map(|(i, j)| a[i].abs_diff(a[j]))
                .min()
                .unwrap();
            assert_eq!(closest, brute);
        }
    }
    let words: Vec<String> = (0..400)
        .map(|_| {
            (0..3 + rng.below(3))
                .map(|_| (b'a' + rng.below(4) as u8) as char)
                .collect()
        })
        .collect();
    let mut by_sorted: HashMap<Vec<u8>, Vec<&str>> = HashMap::new();
    for w in &words {
        let mut k = w.clone().into_bytes();
        k.sort();
        by_sorted.entry(k).or_default().push(w);
    }
    let mut by_counts: HashMap<[u8; 26], Vec<&str>> = HashMap::new();
    for w in &words {
        let mut c = [0u8; 26];
        for b in w.bytes() {
            c[(b - b'a') as usize] += 1;
        }
        by_counts.entry(c).or_default().push(w);
    }

    let (g1, g2) = (
        norm_groups(by_sorted.into_values().collect()),
        norm_groups(by_counts.into_values().collect()),
    );
    assert_eq!(g1, g2);
    println!(
        "== (h) reduce to sorting: uniqueness, closest pair on a line, {} anagram groups from 400 words (sorted-letters key == count-signature key)",
        g1.len()
    );

    println!("\n  mini catalog: if you see ...                           think ...");
    for (p, c) in [
        (
            "fewest moves / steps in a puzzle or game",
            "BFS on the state graph (IDA*/A* with a heuristic if it is huge)",
        ),
        (
            "either/or constraints, x OR y, 'at most one of'",
            "2-SAT -> SCC (3+ literals per clause: NP-hard, use a SAT solver)",
        ),
        (
            "match n workers to n jobs, minimise total cost",
            "assignment -> Hungarian / min-cost flow",
        ),
        (
            "max matching, no weights",
            "bipartite -> max flow / Hopcroft-Karp; König: = min vertex cover",
        ),
        (
            "split into two groups, no conflict inside a group",
            "bipartite test (odd cycle = proof it is impossible)",
        ),
        (
            "pick non-overlapping intervals, maximise weight",
            "sort by end + DP + binary search",
        ),
        (
            "fewest rooms / machines / registers",
            "interval colouring = max overlap (sweep + heap)",
        ),
        (
            "connect these points as cheaply as possible",
            "MST if you may use only the points; Steiner tree if extra hubs help",
        ),
        (
            "best contiguous block / rectangle",
            "Kadane; 2-D = collapse rows, then Kadane",
        ),
        (
            "duplicates, closest pair, groups, 'is it a permutation of'",
            "sort first (or hash); adjacent elements tell all",
        ),
        (
            "precedence / ordering constraints",
            "DAG; see the graph recipes (cycle check via SCC)",
        ),
        (
            "count paths / ways, optimal substructure",
            "dynamic programming (see r137)",
        ),
        (
            "nearest thing to this point",
            "spatial index (r277) or approximate NN (r140-r143)",
        ),
        (
            "shortest route with weights",
            "Dijkstra (non-negative) / Bellman-Ford (negative) / BFS (unit)",
        ),
        (
            "is x prime, factor n, modular roots, discrete log",
            "number theory toolkit (r275)",
        ),
    ] {
        println!("  {p:<55} -> {c}");
    }
    println!("OK");
}
