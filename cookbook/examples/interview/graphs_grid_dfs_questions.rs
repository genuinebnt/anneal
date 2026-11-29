//! RECIPE 4715 (interview): grids as graphs: Number of Islands (DFS, BFS, union-find), Max Area, Flood Fill, Shortest Bridge.
//! LEVEL: advanced
//! Use in: preparing for coding interviews; treating each cell as a node and flooding a region with an explicit stack.   Run: cargo run --release --example graphs_grid_dfs_questions
//! COMMON USES: phone screens and on-sites, image editors (paint bucket), map and game boards, connected regions.
#![allow(dead_code)]
//! Read: https://www.techinterviewhandbook.org/grind75 , https://neetcode.io/practice , https://interviewing.io/rust-interview-questions , https://cp-algorithms.com/
//!
//! QUESTION BANK (a generator reads these lines; the graphs set below shares one numbering)
//! Q1. Number of Islands (DFS with an explicit stack, BFS, union-find) and Max Area of Island. [Medium] [asked: very common]
//! Q2. Flood Fill. [Easy] [asked: common]
//! Q12. Shortest Bridge (DFS to find an island, then BFS outward). [Medium] [asked: occasional]
//!
//! THE SET: the graphs questions are split by pattern, one file each. A note such as "(Q2)"
//! means that question, in whichever file holds it:
//!   graphs_basics_questions                  graph basics: Q25 Q3 Q23
//!   graphs_grid_dfs_questions                islands and flood fill: Q1 Q2 Q12
//!   graphs_grid_bfs_questions                grid BFS: Q4 Q5 Q9
//!   graphs_grid_border_questions             searching from the border: Q6 Q7
//!   graphs_implicit_bfs_questions            implicit state graphs: Q8 Q10 Q11
//!   graphs_coloring_bridges_euler_questions  colouring, bridges and Euler paths: Q13 Q22 Q24
//!   graphs_and_union_find_questions          union-find: Q14 Q15 Q16 Q17
//!   graphs_shortest_path_mst_questions       shortest paths and MST: Q18 Q19 Q20 Q21
//!
//! Every question: statement, approach (brute force then optimal, complexity, pattern), Rust wrinkle, solution(s), a brute-force oracle
//! with 2000 seeded xorshift cases plus edge cases, and what the interviewer is really testing.
//!
//! GRAPH CHECKLIST (say it first in the interview): is it directed? weighted (non-negative? negative?) ? connected? how big are V
//! and E? "shortest" with unit edges -> BFS; non-negative weights -> Dijkstra; at most k edges -> Bellman-Ford rounds; "are these
//! connected" with merges -> union-find; implicit states (locks, words, boards) -> BFS over generated neighbours.

use std::collections::VecDeque;

struct Rng(u64);
impl Rng {
    fn new(seed: u64) -> Self {
        Rng(seed | 1)
    }
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
    fn int(&mut self, lo: i64, hi: i64) -> i64 {
        lo + (self.next() % (hi - lo + 1) as u64) as i64
    }
    fn shuffle<T>(&mut self, v: &mut [T]) {
        for i in (1..v.len()).rev() {
            let j = self.below(i + 1);
            v.swap(i, j);
        }
    }
}
const CASES: usize = 2000;

// ---------- shared helpers (the same in every graphs file that uses them) ----------
type Grid = Vec<Vec<u8>>;
const DIRS: [(isize, isize); 4] = [(0, 1), (1, 0), (0, -1), (-1, 0)];
fn dims<T>(g: &[Vec<T>]) -> (usize, usize) {
    (g.len(), g.first().map_or(0, |r| r.len()))
}
/// In-bounds neighbours of (r, c) without ever forming a negative `usize`: `checked_add_signed` returns `None` on underflow.
fn neighbors(
    r: usize,
    c: usize,
    rows: usize,
    cols: usize,
    dirs: &'static [(isize, isize)],
) -> impl Iterator<Item = (usize, usize)> {
    dirs.iter().filter_map(move |&(dr, dc)| {
        let (nr, nc) = (r.checked_add_signed(dr)?, c.checked_add_signed(dc)?);
        (nr < rows && nc < cols).then_some((nr, nc))
    })
}
fn n4(r: usize, c: usize, rows: usize, cols: usize) -> impl Iterator<Item = (usize, usize)> {
    neighbors(r, c, rows, cols, &DIRS)
}
fn rand_grid(rng: &mut Rng, max_dim: usize, ones_in: usize) -> Grid {
    let (r, c) = (1 + rng.below(max_dim), 1 + rng.below(max_dim));
    (0..r)
        .map(|_| (0..c).map(|_| u8::from(rng.below(ones_in) == 0)).collect())
        .collect()
}

struct Uf {
    p: Vec<usize>,
    size: Vec<usize>,
    comps: usize,
}
impl Uf {
    fn new(n: usize) -> Self {
        Uf {
            p: (0..n).collect(),
            size: vec![1; n],
            comps: n,
        }
    }
    fn find(&mut self, mut x: usize) -> usize {
        while self.p[x] != x {
            self.p[x] = self.p[self.p[x]]; // path halving
            x = self.p[x];
        }
        x
    }
    /// Returns false when a and b were already connected (that edge closes a cycle).
    fn union(&mut self, a: usize, b: usize) -> bool {
        let (mut a, mut b) = (self.find(a), self.find(b));
        if a == b {
            return false;
        }
        if self.size[a] < self.size[b] {
            std::mem::swap(&mut a, &mut b);
        }
        self.p[b] = a;
        self.size[a] += self.size[b];
        self.comps -= 1;
        true
    }
}

// ================================================================================================
/// Q1. NUMBER OF ISLANDS (count 4-connected groups of 1s in a grid) and MAX AREA OF ISLAND.
///   [[1,1,0],[0,1,0],[0,0,1]] -> 2 islands, max area 3
///
/// APPROACH. Treat each cell as a node and 4 neighbours as edges. Scan the grid; each unvisited land cell starts a new island:
/// flood it (DFS or BFS) so it is never counted again. O(mn) time and space. Three equivalent engines: DFS with an EXPLICIT STACK
/// (recursion can overflow on a 1000 x 1000 all-land grid), BFS with a `VecDeque`, and UNION-FIND (islands = land cells minus
/// successful unions; the right choice when land is added over time: Number of Islands II). Max area = largest flood size.
/// RUST. Do not recurse on big grids: Rust has no tail-call guarantee and the default main-thread stack is ~8 MB. Mark visited
/// when you PUSH (not when you pop) or cells enter the stack many times. Borrowing: reading `g` while mutating `seen` is fine since
/// they are separate allocations; mutating the input grid to mark cells needs `&mut` and loses the caller's data.
/// INTERVIEWER IS TESTING: visited-at-push, bounds without underflow, and whether you can swap DFS/BFS/union-find on demand.
fn islands_dfs(g: &Grid) -> usize {
    let (rows, cols) = dims(g);
    let mut seen = vec![vec![false; cols]; rows];
    let mut count = 0;
    for r in 0..rows {
        for c in 0..cols {
            if g[r][c] == 1 && !seen[r][c] {
                count += 1;
                seen[r][c] = true;
                let mut stack = vec![(r, c)];
                while let Some((cr, cc)) = stack.pop() {
                    for (nr, nc) in n4(cr, cc, rows, cols) {
                        if g[nr][nc] == 1 && !seen[nr][nc] {
                            seen[nr][nc] = true;
                            stack.push((nr, nc));
                        }
                    }
                }
            }
        }
    }
    count
}
fn islands_bfs(g: &Grid) -> usize {
    let (rows, cols) = dims(g);
    let mut seen = vec![vec![false; cols]; rows];
    let mut count = 0;
    for r in 0..rows {
        for c in 0..cols {
            if g[r][c] == 1 && !seen[r][c] {
                count += 1;
                seen[r][c] = true;
                let mut q = VecDeque::from([(r, c)]);
                while let Some((cr, cc)) = q.pop_front() {
                    for (nr, nc) in n4(cr, cc, rows, cols) {
                        if g[nr][nc] == 1 && !seen[nr][nc] {
                            seen[nr][nc] = true;
                            q.push_back((nr, nc));
                        }
                    }
                }
            }
        }
    }
    count
}
fn islands_uf(g: &Grid) -> usize {
    let (rows, cols) = dims(g);
    let mut uf = Uf::new(rows * cols);
    let mut land = 0;
    let mut merges = 0;
    for r in 0..rows {
        for c in 0..cols {
            if g[r][c] == 1 {
                land += 1;
                // only look right and down so each edge is considered once
                for (nr, nc) in [(r + 1, c), (r, c + 1)] {
                    if nr < rows
                        && nc < cols
                        && g[nr][nc] == 1
                        && uf.union(r * cols + c, nr * cols + nc)
                    {
                        merges += 1;
                    }
                }
            }
        }
    }
    land - merges
}
fn max_area_of_island(g: &Grid) -> usize {
    let (rows, cols) = dims(g);
    let mut seen = vec![vec![false; cols]; rows];
    let mut best = 0;
    for r in 0..rows {
        for c in 0..cols {
            if g[r][c] == 1 && !seen[r][c] {
                seen[r][c] = true;
                let (mut stack, mut area) = (vec![(r, c)], 0);
                while let Some((cr, cc)) = stack.pop() {
                    area += 1;
                    for (nr, nc) in n4(cr, cc, rows, cols) {
                        if g[nr][nc] == 1 && !seen[nr][nc] {
                            seen[nr][nc] = true;
                            stack.push((nr, nc));
                        }
                    }
                }
                best = best.max(area);
            }
        }
    }
    best
}
fn sink_rec(g: &mut Grid, r: usize, c: usize) -> usize {
    if g[r][c] != 1 {
        return 0;
    }
    g[r][c] = 2;
    let (rows, cols) = dims(g);
    1 + n4(r, c, rows, cols)
        .collect::<Vec<_>>()
        .into_iter()
        .map(|(nr, nc)| sink_rec(g, nr, nc))
        .sum::<usize>()
}
fn q1() {
    let mut rng = Rng::new(1);
    for _ in 0..CASES {
        let g = rand_grid(&mut rng, 7, 2);
        let mut copy = g.clone();
        let (rows, cols) = dims(&g);
        let (mut want, mut want_area) = (0, 0);
        for r in 0..rows {
            for c in 0..cols {
                let a = sink_rec(&mut copy, r, c); // recursive oracle
                if a > 0 {
                    want += 1;
                    want_area = want_area.max(a);
                }
            }
        }
        assert_eq!(
            (islands_dfs(&g), islands_bfs(&g), islands_uf(&g)),
            (want, want, want),
            "{g:?}"
        );
        assert_eq!(max_area_of_island(&g), want_area, "{g:?}");
    }
    assert_eq!(
        islands_dfs(&vec![vec![1, 1, 0], vec![0, 1, 0], vec![0, 0, 1]]),
        2
    );
    assert_eq!(islands_uf(&vec![]), 0);
}

// ================================================================================================
/// Q2. FLOOD FILL. Starting at (sr, sc) recolour the 4-connected region of the same colour to `color` (paint-bucket tool).
///   [[1,1,1],[1,1,0],[1,0,1]], (1,1), 2 -> [[2,2,2],[2,2,0],[2,0,1]]
///
/// APPROACH. Graph search from the start over cells equal to the ORIGINAL colour: O(mn). The famous trap: if the new colour equals the
/// old one, a "visited = colour changed" scheme loops forever; return early. Using the recolour itself as the visited mark
/// keeps O(1) extra space apart from the stack.
/// RUST. `image: &mut Vec<Vec<i32>>` is modified in place; capture `old = image[sr][sc]` first because the cell changes
/// during the search. Explicit stack again to avoid deep recursion.
/// INTERVIEWER IS TESTING: the same-colour infinite loop, empty images, and out-of-range start.
fn flood_fill(image: &mut [Vec<i32>], sr: usize, sc: usize, color: i32) {
    let (rows, cols) = dims(image);
    if sr >= rows || sc >= cols || image[sr][sc] == color {
        return;
    }
    let old = image[sr][sc];
    image[sr][sc] = color;
    let mut stack = vec![(sr, sc)];
    while let Some((r, c)) = stack.pop() {
        for (nr, nc) in n4(r, c, rows, cols) {
            if image[nr][nc] == old {
                image[nr][nc] = color;
                stack.push((nr, nc));
            }
        }
    }
}
fn flood_rec(image: &mut [Vec<i32>], r: usize, c: usize, old: i32, color: i32) {
    if image[r][c] != old {
        return;
    }
    image[r][c] = color;
    let (rows, cols) = dims(image);
    for (nr, nc) in n4(r, c, rows, cols).collect::<Vec<_>>() {
        flood_rec(image, nr, nc, old, color);
    }
}
fn q2() {
    let mut rng = Rng::new(2);
    for _ in 0..CASES {
        let (rows, cols) = (1 + rng.below(6), 1 + rng.below(6));
        let img: Vec<Vec<i32>> = (0..rows)
            .map(|_| (0..cols).map(|_| rng.below(3) as i32).collect())
            .collect();
        let (sr, sc, color) = (rng.below(rows), rng.below(cols), rng.below(4) as i32);
        let mut a = img.clone();
        flood_fill(&mut a, sr, sc, color);
        let mut b = img.clone();
        if img[sr][sc] != color {
            let old = img[sr][sc];
            flood_rec(&mut b, sr, sc, old, color);
        }
        assert_eq!(a, b, "{img:?}");
    }
    let mut img = vec![vec![1, 1, 1], vec![1, 1, 0], vec![1, 0, 1]];
    flood_fill(&mut img, 1, 1, 2);
    assert_eq!(img, vec![vec![2, 2, 2], vec![2, 2, 0], vec![2, 0, 1]]);
}

// ================================================================================================
/// Q12. SHORTEST BRIDGE. A 0/1 grid contains exactly two islands. Flip the fewest 0s to 1 to connect them.
///   [[0,1],[1,0]] -> 1;   [[1,1,1,1,1],[1,0,0,0,1],[1,0,1,0,1],[1,0,0,0,1],[1,1,1,1,1]] -> 1
///
/// APPROACH. Step 1: DFS (explicit stack) from the first land cell to collect and mark ALL cells of island A. Step 2: multi-source BFS
/// outward from every cell of A over water, one ring per level; the first time the frontier touches an unmarked land cell (island B)
/// the number of completed rings is the number of zeros to flip. O(mn). Oracle: minimum Manhattan distance between a cell of A and a cell of B, minus 1.
/// RUST. Reuse a single `seen` matrix for both phases (island A marked in step 1 is the BFS's starting layer). Rings: capture the
/// queue length per level as in Q4.
/// INTERVIEWER IS TESTING: composing two traversals and the off-by-one between distance and flips.
fn shortest_bridge(g: &Grid) -> usize {
    let (rows, cols) = dims(g);
    let mut seen = vec![vec![false; cols]; rows];
    let start = (0..rows)
        .flat_map(|r| (0..cols).map(move |c| (r, c)))
        .find(|&(r, c)| g[r][c] == 1)
        .unwrap();
    let (mut stack, mut q) = (vec![start], VecDeque::new());
    seen[start.0][start.1] = true;
    while let Some((r, c)) = stack.pop() {
        q.push_back((r, c));
        for (nr, nc) in n4(r, c, rows, cols) {
            if g[nr][nc] == 1 && !seen[nr][nc] {
                seen[nr][nc] = true;
                stack.push((nr, nc));
            }
        }
    }
    let mut flips = 0;
    while !q.is_empty() {
        for _ in 0..q.len() {
            let (r, c) = q.pop_front().unwrap();
            for (nr, nc) in n4(r, c, rows, cols) {
                if seen[nr][nc] {
                    continue;
                }
                if g[nr][nc] == 1 {
                    return flips;
                }
                seen[nr][nc] = true;
                q.push_back((nr, nc));
            }
        }
        flips += 1;
    }
    unreachable!("the problem guarantees two islands")
}
fn q12() {
    let mut rng = Rng::new(12);
    let mut tested = 0;
    while tested < CASES {
        let g = rand_grid(&mut rng, 7, 3);
        if islands_dfs(&g) != 2 {
            continue; // the question promises exactly two islands: resample until we get one
        }
        tested += 1;
        // label cells by island with the union-find helper
        let (rows, cols) = dims(&g);
        let mut uf = Uf::new(rows * cols);
        for r in 0..rows {
            for c in 0..cols {
                if g[r][c] == 1 {
                    for (nr, nc) in n4(r, c, rows, cols) {
                        if g[nr][nc] == 1 {
                            uf.union(r * cols + c, nr * cols + nc);
                        }
                    }
                }
            }
        }
        let land: Vec<(usize, usize)> = (0..rows)
            .flat_map(|r| (0..cols).map(move |c| (r, c)))
            .filter(|&(r, c)| g[r][c] == 1)
            .collect();
        let mut best = usize::MAX;
        for &(r1, c1) in &land {
            for &(r2, c2) in &land {
                if uf.find(r1 * cols + c1) != uf.find(r2 * cols + c2) {
                    best = best.min(r1.abs_diff(r2) + c1.abs_diff(c2) - 1);
                }
            }
        }
        assert_eq!(shortest_bridge(&g), best, "{g:?}");
    }
    assert_eq!(shortest_bridge(&vec![vec![0, 1], vec![1, 0]]), 1);
    let ring: Grid = ["11111", "10001", "10101", "10001", "11111"]
        .iter()
        .map(|s| s.bytes().map(|b| b - b'0').collect())
        .collect();
    assert_eq!(shortest_bridge(&ring), 1);
}

fn main() {
    let qs: [(&str, fn()); 3] = [("Q1", q1), ("Q2", q2), ("Q12", q12)];
    for (name, q) in qs {
        q();
        println!("{name}: ok");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // every check main() runs, one test each
    #[test]
    fn q1_checks() {
        q1();
    }
    #[test]
    fn q2_checks() {
        q2();
    }
    #[test]
    fn q12_checks() {
        q12();
    }

    // behaviour the header promises
    #[test]
    fn an_explicit_stack_survives_a_huge_island() {
        // a recursive flood fill would need a million frames here
        assert_eq!(islands_dfs(&vec![vec![1; 1000]; 1000]), 1);
    }
}
