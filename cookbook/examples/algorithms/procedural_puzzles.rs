//! RECIPE 260 (algorithms): procedural puzzles with ASCII pictures: mazes from four generators, checked as spanning trees and solved by BFS and A*.
//! LEVEL: advanced
//! Use in: game level generation, test-data generation, path finding on grids, algorithm interviews.   Run: cargo run --release --example procedural_puzzles
//! COMMON USES: roguelike/maze level generators, path finding on grid maps, random spanning trees for test data.
#![allow(dead_code)]
//!
//! Each section is a small, classic algorithm with a SELF-CHECK that does not trust the algorithm.
//! Mazes (4 generators: recursive backtracker, Kruskal, Prim, Wilson) are verified to be spanning trees (n-1 passages,
//! connected, acyclic); the solver's path is verified shortest, and BFS and A* agree on its length.
//!
//! THE SET: the puzzle sections are split by topic, one file each. Sections keep their numbers, so "section 4" means that
//! section, in whichever file holds it:
//!   procedural_puzzles                                     1 mazes: four generators, a spanning-tree check, BFS and A*
//!   procedural_puzzles_sudoku_and_queens                   2 Sudoku by Dancing Links and backtracking, 3 N-queens
//!   procedural_puzzles_wfc_and_islands                     4 wave function collapse, 5 flood fill and union-find
//!   procedural_puzzles_knight_hanoi_gray_and_permutations  6 knight's tour, 7 Hanoi, 8 Gray codes, 9 permutations
//! The generator a file needs starts at a fixed state: the one the earlier sections leave behind in the full run, so
//! the mazes, maps and tours printed stay as they were before the split.
//!
//! Read: https://en.wikipedia.org/wiki/Maze_generation_algorithm
//! Read: https://cp-algorithms.com/data_structures/disjoint_set_union.html

use std::cmp::Reverse;
use std::collections::{BTreeSet, BinaryHeap, VecDeque};

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
    fn shuffle<T>(&mut self, v: &mut [T]) {
        for i in (1..v.len()).rev() {
            v.swap(i, self.below(i + 1));
        }
    }
}

struct Dsu {
    parent: Vec<usize>,
    sets: usize,
}
impl Dsu {
    fn new(n: usize) -> Self {
        Dsu {
            parent: (0..n).collect(),
            sets: n,
        }
    }
    fn find(&mut self, mut x: usize) -> usize {
        while self.parent[x] != x {
            self.parent[x] = self.parent[self.parent[x]];
            x = self.parent[x];
        }
        x
    }
    fn union(&mut self, a: usize, b: usize) -> bool {
        let (ra, rb) = (self.find(a), self.find(b));
        if ra == rb {
            return false;
        }
        self.parent[rb] = ra;
        self.sets -= 1;
        true
    }
}

// ---------------- 1. mazes ----------------
struct Maze {
    w: usize,
    h: usize,
    open: BTreeSet<(usize, usize)>, // passages, stored as (smaller, larger) cell index
}
impl Maze {
    fn new(w: usize, h: usize) -> Self {
        Maze {
            w,
            h,
            open: BTreeSet::new(),
        }
    }
    fn grid_neighbors(&self, c: usize) -> Vec<usize> {
        let (x, y) = (c % self.w, c / self.w);
        let mut v = Vec::new();
        if y > 0 {
            v.push(c - self.w);
        }
        if x + 1 < self.w {
            v.push(c + 1);
        }
        if y + 1 < self.h {
            v.push(c + self.w);
        }
        if x > 0 {
            v.push(c - 1);
        }
        v
    }
    fn carve(&mut self, a: usize, b: usize) {
        self.open.insert((a.min(b), a.max(b)));
    }
    fn is_open(&self, a: usize, b: usize) -> bool {
        self.open.contains(&(a.min(b), a.max(b)))
    }
    fn moves(&self, c: usize) -> Vec<usize> {
        self.grid_neighbors(c)
            .into_iter()
            .filter(|&n| self.is_open(c, n))
            .collect()
    }
    fn render(&self, path: &[usize]) -> String {
        let on_path: BTreeSet<usize> = path.iter().copied().collect();
        let mut s = String::new();
        for y in 0..self.h {
            for x in 0..self.w {
                s += "+";
                s += if y > 0 && self.is_open(y * self.w + x, (y - 1) * self.w + x) {
                    "   "
                } else {
                    "---"
                };
            }
            s += "+\n";
            for x in 0..self.w {
                let c = y * self.w + x;
                s += if x > 0 && self.is_open(c, c - 1) {
                    " "
                } else {
                    "|"
                };
                s += if on_path.contains(&c) { " . " } else { "   " };
            }
            s += "|\n";
        }
        s + &"+---".repeat(self.w) + "+\n"
    }
    fn dead_ends(&self) -> usize {
        (0..self.w * self.h)
            .filter(|&c| self.moves(c).len() == 1)
            .count()
    }
}

fn backtracker(w: usize, h: usize, rng: &mut Rng) -> Maze {
    let mut m = Maze::new(w, h);
    let mut seen = vec![false; w * h];
    let mut stack = vec![rng.below(w * h)];
    seen[stack[0]] = true;
    while let Some(&cur) = stack.last() {
        let free: Vec<usize> = m
            .grid_neighbors(cur)
            .into_iter()
            .filter(|&n| !seen[n])
            .collect();
        if free.is_empty() {
            stack.pop(); // dead end: backtrack
        } else {
            let n = free[rng.below(free.len())];
            m.carve(cur, n);
            seen[n] = true;
            stack.push(n);
        }
    }
    m
}
fn kruskal_maze(w: usize, h: usize, rng: &mut Rng) -> Maze {
    let mut m = Maze::new(w, h);
    let mut edges: Vec<(usize, usize)> = (0..w * h)
        .flat_map(|c| {
            m.grid_neighbors(c)
                .into_iter()
                .filter(move |&n| n > c)
                .map(move |n| (c, n))
        })
        .collect();
    rng.shuffle(&mut edges);
    let mut d = Dsu::new(w * h);
    for (a, b) in edges {
        if d.union(a, b) {
            m.carve(a, b);
        }
    }
    m
}
fn prim_maze(w: usize, h: usize, rng: &mut Rng) -> Maze {
    let mut m = Maze::new(w, h);
    let mut seen = vec![false; w * h];
    let start = rng.below(w * h);
    seen[start] = true;
    let mut frontier: Vec<(usize, usize)> = m
        .grid_neighbors(start)
        .into_iter()
        .map(|n| (start, n))
        .collect();
    while !frontier.is_empty() {
        let i = rng.below(frontier.len());
        let (a, b) = frontier.swap_remove(i);
        if seen[b] {
            continue;
        }
        m.carve(a, b);
        seen[b] = true;
        frontier.extend(
            m.grid_neighbors(b)
                .into_iter()
                .filter(|&n| !seen[n])
                .map(|n| (b, n)),
        );
    }
    m
}
/// Wilson: loop-erased random walks => a UNIFORMLY random spanning tree.
fn wilson_maze(w: usize, h: usize, rng: &mut Rng) -> Maze {
    let mut m = Maze::new(w, h);
    let n = w * h;
    let mut in_tree = vec![false; n];
    in_tree[rng.below(n)] = true;
    let mut next = vec![usize::MAX; n];
    for start in 0..n {
        let mut cur = start;
        while !in_tree[cur] {
            let nb = m.grid_neighbors(cur);
            next[cur] = nb[rng.below(nb.len())]; // overwriting `next` erases loops
            cur = next[cur];
        }
        cur = start;
        while !in_tree[cur] {
            m.carve(cur, next[cur]);
            in_tree[cur] = true;
            cur = next[cur];
        }
    }
    m
}
fn assert_spanning_tree(m: &Maze) {
    let n = m.w * m.h;
    assert_eq!(m.open.len(), n - 1, "n-1 passages");
    let mut d = Dsu::new(n);
    for &(a, b) in &m.open {
        assert!(d.union(a, b), "no cycle");
    }
    assert_eq!(d.sets, 1, "connected");
}
fn bfs_path(m: &Maze, s: usize, t: usize) -> (Vec<usize>, usize) {
    let mut par = vec![usize::MAX; m.w * m.h];
    par[s] = s;
    let (mut q, mut expanded) = (VecDeque::from([s]), 0);
    while let Some(c) = q.pop_front() {
        expanded += 1;
        if c == t {
            break;
        }
        for nb in m.moves(c) {
            if par[nb] == usize::MAX {
                par[nb] = c;
                q.push_back(nb);
            }
        }
    }
    (unwind(&par, s, t), expanded)
}
fn unwind(par: &[usize], s: usize, t: usize) -> Vec<usize> {
    let mut p = vec![t];
    while *p.last().unwrap() != s {
        p.push(par[*p.last().unwrap()]);
    }
    p.reverse();
    p
}
fn astar_path(m: &Maze, s: usize, t: usize) -> (Vec<usize>, usize) {
    let h = |c: usize| (c % m.w).abs_diff(t % m.w) + (c / m.w).abs_diff(t / m.w);
    let mut g = vec![usize::MAX; m.w * m.h];
    let mut par = vec![usize::MAX; m.w * m.h];
    g[s] = 0;
    let (mut heap, mut expanded) = (BinaryHeap::from([Reverse((h(s), s))]), 0);
    while let Some(Reverse((_, c))) = heap.pop() {
        expanded += 1;
        if c == t {
            break;
        }
        for nb in m.moves(c) {
            if g[c] + 1 < g[nb] {
                g[nb] = g[c] + 1;
                par[nb] = c;
                heap.push(Reverse((g[nb] + h(nb), nb)));
            }
        }
    }
    (unwind(&par, s, t), expanded)
}
fn count_simple_paths(m: &Maze, cur: usize, t: usize, seen: &mut Vec<bool>) -> usize {
    if cur == t {
        return 1;
    }
    seen[cur] = true;
    let mut total = 0;
    for n in m.moves(cur) {
        if !seen[n] {
            total += count_simple_paths(m, n, t, seen);
        }
    }
    seen[cur] = false;
    total
}
fn mazes_section(rng: &mut Rng) {
    type Gen = fn(usize, usize, &mut Rng) -> Maze;
    let gens: [(&str, Gen); 4] = [
        ("backtracker", backtracker),
        ("kruskal", kruskal_maze),
        ("prim", prim_maze),
        ("wilson", wilson_maze),
    ];
    println!(
        "1. mazes: every generator must yield a spanning tree (n-1 passages, connected, acyclic)"
    );
    for (name, g) in gens {
        let mut dead = 0.0;
        for i in 0..60 {
            let (w, h) = (2 + i % 14, 2 + (i * 7) % 11);
            assert_spanning_tree(&g(w, h, rng));
        }
        for _ in 0..20 {
            dead += g(20, 20, rng).dead_ends() as f64 / 400.0;
        }
        println!(
            "   {name:<12} 60 random sizes OK; dead-end fraction on 20x20: {:.2}",
            dead / 20.0
        );
    }
    let m = backtracker(14, 6, rng);
    let t = 14 * 6 - 1;
    let (pb, eb) = bfs_path(&m, 0, t);
    let (pa, ea) = astar_path(&m, 0, t);
    let mut seen = vec![false; 14 * 6];
    assert_eq!(
        count_simple_paths(&m, 0, t, &mut seen),
        1,
        "perfect maze: exactly one route"
    );
    assert_eq!(pb, pa, "unique path, so BFS and A* agree");
    print!(
        "{}",
        m.render(&pb)
            .lines()
            .map(|l| format!("   {l}\n"))
            .collect::<String>()
    );
    println!(
        "   solved: path length {} (BFS expanded {eb} cells, A* {ea})",
        pb.len() - 1
    );
    // braid: knock out 8 walls -> loops; now shortest != only path, A* must still match BFS
    let mut loops = backtracker(20, 10, rng);
    for _ in 0..8 {
        let c = rng.below(200);
        let nb = loops.grid_neighbors(c);
        loops.carve(c, nb[rng.below(nb.len())]);
    }
    let (p1, p2) = (bfs_path(&loops, 0, 199).0, astar_path(&loops, 0, 199).0);
    assert_eq!(
        p1.len(),
        p2.len(),
        "A* with an admissible heuristic is optimal"
    );
    assert!(p1.windows(2).all(|w| loops.is_open(w[0], w[1])));
}

fn main() {
    let mut rng = Rng(0xA0761D6478BD642F);
    mazes_section(&mut rng);
    println!("all maze checks passed");
}
