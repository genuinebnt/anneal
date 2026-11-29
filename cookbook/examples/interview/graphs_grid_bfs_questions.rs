//! RECIPE 4716 (interview): BFS on grids: Rotting Oranges, 01 Matrix, Walls and Gates, Shortest Path in a Binary Matrix.
//! LEVEL: advanced
//! Use in: preparing for coding interviews; starting a BFS from many cells at once and reading distances by level.   Run: cargo run --release --example graphs_grid_bfs_questions
//! COMMON USES: phone screens and on-sites, distance maps, spreading and infection models, robot and game paths.
#![allow(dead_code)]
//! Read: https://www.techinterviewhandbook.org/grind75 , https://neetcode.io/practice , https://interviewing.io/rust-interview-questions , https://cp-algorithms.com/
//!
//! QUESTION BANK (a generator reads these lines; the graphs set below shares one numbering)
//! Q4. Rotting Oranges (multi-source BFS by levels). [Medium] [asked: very common]
//! Q5. 01 Matrix (BFS from all zeros) and Walls and Gates. [Medium] [asked: common]
//! Q9. Shortest Path in a Binary Matrix (8 directions). [Medium] [asked: common]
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
const DIRS8: [(isize, isize); 8] = [
    (0, 1),
    (1, 0),
    (0, -1),
    (-1, 0),
    (1, 1),
    (1, -1),
    (-1, 1),
    (-1, -1),
];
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

// ================================================================================================
/// Q4. ROTTING ORANGES. Grid: 0 empty, 1 fresh, 2 rotten. Each minute rotten oranges rot their 4-neighbours. Minutes until none is
/// fresh, or -1 if impossible.   [[2,1,1],[1,1,0],[0,1,1]] -> 4;   [[2,1,1],[0,1,1],[1,0,1]] -> -1
///
/// APPROACH. Simulating minute by minute is O(mn * time). MULTI-SOURCE BFS: enqueue ALL rotten oranges at time 0 and process in LEVELS
/// (`for _ in 0..queue.len()`); each level is one minute. Count fresh oranges up front and decrement when rotted; at the end any
/// fresh left means unreachable. O(mn). The same shape solves "distance to the nearest source" questions (Q5).
/// RUST. Capture `queue.len()` before the inner loop (it changes while you push). Return `Option<usize>` instead of a -1 magic number.
/// Do not add a minute for the last, empty level.
/// INTERVIEWER IS TESTING: multi-source BFS and the off-by-one on the final level.
#[allow(clippy::needless_range_loop)] // the index names a cell in more than one place
fn rotting_oranges(g: &Grid) -> Option<usize> {
    let (rows, cols) = dims(g);
    let mut grid = g.clone();
    let mut q = VecDeque::new();
    let mut fresh = 0;
    for r in 0..rows {
        for c in 0..cols {
            match grid[r][c] {
                2 => q.push_back((r, c)),
                1 => fresh += 1,
                _ => {}
            }
        }
    }
    let mut minutes = 0;
    while fresh > 0 && !q.is_empty() {
        for _ in 0..q.len() {
            let (r, c) = q.pop_front().unwrap();
            for (nr, nc) in n4(r, c, rows, cols) {
                if grid[nr][nc] == 1 {
                    grid[nr][nc] = 2;
                    fresh -= 1;
                    q.push_back((nr, nc));
                }
            }
        }
        minutes += 1;
    }
    (fresh == 0).then_some(minutes)
}
fn rotting_oracle(g: &Grid) -> Option<usize> {
    let (rows, cols) = dims(g);
    let mut grid = g.clone();
    let mut minutes = 0;
    loop {
        let mut next = grid.clone();
        let mut changed = false;
        for r in 0..rows {
            for c in 0..cols {
                if grid[r][c] == 1 && n4(r, c, rows, cols).any(|(nr, nc)| grid[nr][nc] == 2) {
                    next[r][c] = 2;
                    changed = true;
                }
            }
        }
        if !changed {
            break;
        }
        grid = next;
        minutes += 1;
    }
    grid.iter()
        .all(|row| row.iter().all(|&x| x != 1))
        .then_some(minutes)
}
fn q4() {
    let mut rng = Rng::new(4);
    for _ in 0..CASES {
        let (rows, cols) = (1 + rng.below(6), 1 + rng.below(6));
        let g: Grid = (0..rows)
            .map(|_| (0..cols).map(|_| [0, 1, 1, 1, 2][rng.below(5)]).collect())
            .collect();
        assert_eq!(rotting_oranges(&g), rotting_oracle(&g), "{g:?}");
    }
    assert_eq!(
        rotting_oranges(&vec![vec![2, 1, 1], vec![1, 1, 0], vec![0, 1, 1]]),
        Some(4)
    );
    assert_eq!(
        rotting_oranges(&vec![vec![2, 1, 1], vec![0, 1, 1], vec![1, 0, 1]]),
        None
    );
    assert_eq!(rotting_oranges(&vec![vec![0]]), Some(0));
}

// ================================================================================================
/// Q5. 01 MATRIX (distance of each cell to the nearest 0) and WALLS AND GATES (fill each empty room with the distance to its
/// nearest gate; walls block).
///   [[0,0,0],[0,1,0],[1,1,1]] -> [[0,0,0],[0,1,0],[1,2,1]];   rooms use INF = 2147483647, wall -1, gate 0
///
/// APPROACH. Brute force: BFS from every cell, O((mn)^2). Correct trick: REVERSE THE SEARCH. Seed one BFS queue with ALL zeros (gates)
/// at distance 0 and expand outward; the first time a cell is reached is its shortest distance. O(mn). Walls and Gates is the
/// same with walls as obstacles and unreachable rooms left at INF. (Alternative for 01 Matrix: two DP sweeps, top-left then bottom-right.)
/// RUST. Use `usize::MAX` / `i32::MAX` as INF and never add to it. Use the distance matrix itself as visited (INF = unvisited).
/// INTERVIEWER IS TESTING: do you flip to multi-source BFS instead of searching from each cell.
fn zero_one_matrix(g: &Grid) -> Vec<Vec<usize>> {
    let (rows, cols) = dims(g);
    let mut dist = vec![vec![usize::MAX; cols]; rows];
    let mut q = VecDeque::new();
    for r in 0..rows {
        for c in 0..cols {
            if g[r][c] == 0 {
                dist[r][c] = 0;
                q.push_back((r, c));
            }
        }
    }
    while let Some((r, c)) = q.pop_front() {
        for (nr, nc) in n4(r, c, rows, cols) {
            if dist[nr][nc] == usize::MAX {
                dist[nr][nc] = dist[r][c] + 1;
                q.push_back((nr, nc));
            }
        }
    }
    dist
}
const ROOM_INF: i32 = i32::MAX;
fn walls_and_gates(rooms: &mut [Vec<i32>]) {
    let (rows, cols) = dims(rooms);
    let mut q: VecDeque<(usize, usize)> = (0..rows)
        .flat_map(|r| (0..cols).map(move |c| (r, c)))
        .filter(|&(r, c)| rooms[r][c] == 0)
        .collect();
    while let Some((r, c)) = q.pop_front() {
        for (nr, nc) in n4(r, c, rows, cols) {
            if rooms[nr][nc] == ROOM_INF {
                rooms[nr][nc] = rooms[r][c] + 1;
                q.push_back((nr, nc));
            }
        }
    }
}
#[allow(clippy::needless_range_loop)] // the index names a cell in more than one place
fn q5() {
    let mut rng = Rng::new(5);
    for _ in 0..CASES {
        let g = rand_grid(&mut rng, 6, 2);
        let (rows, cols) = dims(&g);
        let got = zero_one_matrix(&g);
        for r in 0..rows {
            for c in 0..cols {
                // no obstacles: BFS distance equals the Manhattan distance to the nearest zero
                let want = (0..rows)
                    .flat_map(|i| (0..cols).map(move |j| (i, j)))
                    .filter(|&(i, j)| g[i][j] == 0)
                    .map(|(i, j)| i.abs_diff(r) + j.abs_diff(c))
                    .min()
                    .unwrap_or(usize::MAX);
                assert_eq!(got[r][c], want, "{g:?}");
            }
        }
        let rooms0: Vec<Vec<i32>> = (0..rows)
            .map(|_| {
                (0..cols)
                    .map(|_| [ROOM_INF, ROOM_INF, ROOM_INF, -1, 0][rng.below(5)])
                    .collect()
            })
            .collect();
        let mut rooms = rooms0.clone();
        walls_and_gates(&mut rooms);
        let mut oracle = rooms0.clone(); // relax to a fixpoint (Bellman-Ford style)
        loop {
            let mut changed = false;
            for r in 0..rows {
                for c in 0..cols {
                    if oracle[r][c] == -1 {
                        continue;
                    }
                    for (nr, nc) in n4(r, c, rows, cols) {
                        if oracle[nr][nc] != -1
                            && oracle[nr][nc] != ROOM_INF
                            && oracle[nr][nc] + 1 < oracle[r][c]
                        {
                            oracle[r][c] = oracle[nr][nc] + 1;
                            changed = true;
                        }
                    }
                }
            }
            if !changed {
                break;
            }
        }
        assert_eq!(rooms, oracle, "{rooms0:?}");
    }
    assert_eq!(
        zero_one_matrix(&vec![vec![0, 0, 0], vec![0, 1, 0], vec![1, 1, 1]]),
        vec![vec![0, 0, 0], vec![0, 1, 0], vec![1, 2, 1]]
    );
}

// ================================================================================================
/// Q9. SHORTEST PATH IN A BINARY MATRIX. n x n grid of 0 (open) / 1 (blocked); move in 8 directions from the top-left to the bottom-right;
/// return the path length in cells, or -1.   [[0,1],[1,0]] -> 2;   [[0,0,0],[1,1,0],[1,1,0]] -> 4
///
/// APPROACH. Unit-cost moves -> BFS from the start, level = number of cells. O(n^2). Check the start and goal are open first.
/// Pattern: BFS shortest path on a grid; only the direction table changes between problems.
/// RUST. `DIRS8` const array plus `neighbors(.., &DIRS8)`. A 1 x 1 open grid has length 1 (start == goal): handle it BEFORE the loop
/// if you test the goal on expansion, or test on dequeue as here.
/// INTERVIEWER IS TESTING: start/goal blocked, the 1 x 1 case, and counting cells vs moves.
fn shortest_binary(g: &Grid) -> Option<usize> {
    let n = g.len();
    if n == 0 || g[0][0] == 1 || g[n - 1][n - 1] == 1 {
        return None;
    }
    let mut dist = vec![vec![usize::MAX; n]; n];
    dist[0][0] = 1;
    let mut q = VecDeque::from([(0, 0)]);
    while let Some((r, c)) = q.pop_front() {
        if (r, c) == (n - 1, n - 1) {
            return Some(dist[r][c]);
        }
        for (nr, nc) in neighbors(r, c, n, n, &DIRS8) {
            if g[nr][nc] == 0 && dist[nr][nc] == usize::MAX {
                dist[nr][nc] = dist[r][c] + 1;
                q.push_back((nr, nc));
            }
        }
    }
    None
}
fn q9() {
    let mut rng = Rng::new(9);
    for _ in 0..CASES {
        let n = 1 + rng.below(6);
        let g: Grid = (0..n)
            .map(|_| (0..n).map(|_| u8::from(rng.below(3) == 0)).collect())
            .collect();
        let mut d = vec![vec![usize::MAX; n]; n];
        if g[0][0] == 0 {
            d[0][0] = 1;
        }
        loop {
            let mut changed = false;
            for r in 0..n {
                for c in 0..n {
                    if g[r][c] == 0 {
                        for (nr, nc) in neighbors(r, c, n, n, &DIRS8) {
                            if d[nr][nc] != usize::MAX && d[nr][nc] + 1 < d[r][c] {
                                d[r][c] = d[nr][nc] + 1;
                                changed = true;
                            }
                        }
                    }
                }
            }
            if !changed {
                break;
            }
        }
        assert_eq!(
            shortest_binary(&g),
            (d[n - 1][n - 1] != usize::MAX).then_some(d[n - 1][n - 1]),
            "{g:?}"
        );
    }
    assert_eq!(shortest_binary(&vec![vec![0, 1], vec![1, 0]]), Some(2));
    assert_eq!(
        shortest_binary(&vec![vec![0, 0, 0], vec![1, 1, 0], vec![1, 1, 0]]),
        Some(4)
    );
    assert_eq!(shortest_binary(&vec![vec![0]]), Some(1));
    assert_eq!(shortest_binary(&vec![vec![1]]), None);
}

fn main() {
    let qs: [(&str, fn()); 3] = [("Q4", q4), ("Q5", q5), ("Q9", q9)];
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
    fn q4_checks() {
        q4();
    }
    #[test]
    fn q5_checks() {
        q5();
    }
    #[test]
    fn q9_checks() {
        q9();
    }

    // behaviour the header promises
    #[test]
    fn multi_source_bfs_on_the_classic_inputs() {
        assert_eq!(rotting_oranges(&vec![vec![0, 2]]), Some(0));
        assert_eq!(
            rotting_oranges(&vec![vec![2, 1, 1], vec![0, 1, 1], vec![1, 0, 1]]),
            None
        );
        let d = zero_one_matrix(&vec![vec![0, 0, 0], vec![0, 1, 0], vec![1, 1, 1]]);
        assert_eq!(d[2], vec![1, 2, 1]);
    }
}
