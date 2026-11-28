//! RECIPE 4717 (interview): search from the border: Pacific Atlantic Water Flow and Surrounded Regions.
//! LEVEL: advanced
//! Use in: preparing for coding interviews; turning a search from every cell into one search from the edges.   Run: cargo run --release --example graphs_grid_border_questions
//! COMMON USES: on-sites, terrain and drainage maps, board games (Go capture), region marking.
#![allow(dead_code)]
//! Read: https://www.techinterviewhandbook.org/grind75 , https://neetcode.io/practice , https://interviewing.io/rust-interview-questions , https://cp-algorithms.com/
//!
//! QUESTION BANK (a generator reads these lines; the graphs set below shares one numbering)
//! Q6. Pacific Atlantic Water Flow (reverse search from the borders). [Medium] [asked: common]
//! Q7. Surrounded Regions. [Medium] [asked: common]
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

// ================================================================================================
/// Q6. PACIFIC ATLANTIC WATER FLOW. Heights grid; water flows to 4-neighbours with height <= current. The Pacific touches the top and left
/// edges, the Atlantic the bottom and right. List the cells from which water can reach BOTH oceans.
///   [[1,2,2,3,5],[3,2,3,4,4],[2,4,5,3,1],[6,7,1,4,5],[5,1,1,2,4]] -> 7 cells
///
/// APPROACH. Brute force: from each cell search downhill to see which borders it reaches, O((mn)^2). Reverse it: start a BFS from
/// each ocean's border cells and move UPHILL (to neighbours with height >= current); the cells reached are exactly those that drain to that
/// ocean. Answer = intersection of the two reached sets. O(mn).
/// RUST. Return a `Vec<(usize, usize)>` in row-major order so tests are deterministic. A small closure/function that takes the
/// start cells keeps the two searches identical.
/// INTERVIEWER IS TESTING: reversing the direction of the search, and corner cells belonging to both borders.
fn reach(h: &[Vec<u8>], starts: Vec<(usize, usize)>) -> Vec<Vec<bool>> {
    let (rows, cols) = dims(h);
    let mut seen = vec![vec![false; cols]; rows];
    let mut q = VecDeque::new();
    for (r, c) in starts {
        if !seen[r][c] {
            seen[r][c] = true;
            q.push_back((r, c));
        }
    }
    while let Some((r, c)) = q.pop_front() {
        for (nr, nc) in n4(r, c, rows, cols) {
            if !seen[nr][nc] && h[nr][nc] >= h[r][c] {
                seen[nr][nc] = true;
                q.push_back((nr, nc));
            }
        }
    }
    seen
}
fn pacific_atlantic(h: &[Vec<u8>]) -> Vec<(usize, usize)> {
    let (rows, cols) = dims(h);
    if rows == 0 {
        return vec![];
    }
    let pac: Vec<_> = (0..rows)
        .map(|r| (r, 0))
        .chain((0..cols).map(|c| (0, c)))
        .collect();
    let atl: Vec<_> = (0..rows)
        .map(|r| (r, cols - 1))
        .chain((0..cols).map(|c| (rows - 1, c)))
        .collect();
    let (p, a) = (reach(h, pac), reach(h, atl));
    (0..rows)
        .flat_map(|r| (0..cols).map(move |c| (r, c)))
        .filter(|&(r, c)| p[r][c] && a[r][c])
        .collect()
}
fn flows_to_borders(h: &[Vec<u8>], r0: usize, c0: usize) -> (bool, bool) {
    let (rows, cols) = dims(h);
    let mut seen = vec![vec![false; cols]; rows];
    let mut stack = vec![(r0, c0)];
    seen[r0][c0] = true;
    let (mut pac, mut atl) = (false, false);
    while let Some((r, c)) = stack.pop() {
        pac |= r == 0 || c == 0;
        atl |= r == rows - 1 || c == cols - 1;
        for (nr, nc) in n4(r, c, rows, cols) {
            if !seen[nr][nc] && h[nr][nc] <= h[r][c] {
                seen[nr][nc] = true;
                stack.push((nr, nc));
            }
        }
    }
    (pac, atl)
}
fn q6() {
    let mut rng = Rng::new(6);
    for _ in 0..CASES {
        let (rows, cols) = (1 + rng.below(5), 1 + rng.below(5));
        let h: Vec<Vec<u8>> = (0..rows)
            .map(|_| (0..cols).map(|_| rng.below(5) as u8).collect())
            .collect();
        let want: Vec<(usize, usize)> = (0..rows)
            .flat_map(|r| (0..cols).map(move |c| (r, c)))
            .filter(|&(r, c)| flows_to_borders(&h, r, c) == (true, true))
            .collect();
        assert_eq!(pacific_atlantic(&h), want, "{h:?}");
    }
    let h: Vec<Vec<u8>> = vec![
        vec![1, 2, 2, 3, 5],
        vec![3, 2, 3, 4, 4],
        vec![2, 4, 5, 3, 1],
        vec![6, 7, 1, 4, 5],
        vec![5, 1, 1, 2, 4],
    ];
    assert_eq!(pacific_atlantic(&h).len(), 7);
}

// ================================================================================================
/// Q7. SURROUNDED REGIONS. Flip every region of 'O' that is completely surrounded by 'X' (not connected to a border) into 'X'.
///   XXXX/XOOX/XXOX/XOXX -> XXXX/XXXX/XXXX/XOXX
///
/// APPROACH. Searching each region and asking "does it touch the border" works but is clumsy. Invert: BFS from every BORDER 'O' and mark
/// everything reachable as SAFE; then flip every unsafe 'O' to 'X'. O(mn) time, O(mn) space (or reuse the board by marking safe cells
/// with a temporary letter).
/// RUST. A `safe` bool matrix keeps the input untouched until the final pass. Seed the queue by iterating the 4 border lines;
/// 1-row or 1-column boards make every cell a border cell.
/// INTERVIEWER IS TESTING: the "mark the survivors" inversion and tiny boards.
fn surrounded_regions(b: &mut Grid) {
    let (rows, cols) = dims(b);
    let mut safe = vec![vec![false; cols]; rows];
    let mut q = VecDeque::new();
    for r in 0..rows {
        for c in 0..cols {
            if (r == 0 || c == 0 || r == rows - 1 || c == cols - 1) && b[r][c] == b'O' {
                safe[r][c] = true;
                q.push_back((r, c));
            }
        }
    }
    while let Some((r, c)) = q.pop_front() {
        for (nr, nc) in n4(r, c, rows, cols) {
            if b[nr][nc] == b'O' && !safe[nr][nc] {
                safe[nr][nc] = true;
                q.push_back((nr, nc));
            }
        }
    }
    for r in 0..rows {
        for c in 0..cols {
            if b[r][c] == b'O' && !safe[r][c] {
                b[r][c] = b'X';
            }
        }
    }
}
fn surrounded_oracle(b: &Grid) -> Grid {
    let (rows, cols) = dims(b);
    let mut out = b.clone();
    let mut done = vec![vec![false; cols]; rows];
    for r in 0..rows {
        for c in 0..cols {
            if b[r][c] == b'O' && !done[r][c] {
                let (mut stack, mut cells, mut touches) = (vec![(r, c)], vec![], false);
                done[r][c] = true;
                while let Some((cr, cc)) = stack.pop() {
                    cells.push((cr, cc));
                    touches |= cr == 0 || cc == 0 || cr == rows - 1 || cc == cols - 1;
                    for (nr, nc) in n4(cr, cc, rows, cols) {
                        if b[nr][nc] == b'O' && !done[nr][nc] {
                            done[nr][nc] = true;
                            stack.push((nr, nc));
                        }
                    }
                }
                if !touches {
                    cells.iter().for_each(|&(i, j)| out[i][j] = b'X');
                }
            }
        }
    }
    out
}
fn q7() {
    let mut rng = Rng::new(7);
    for _ in 0..CASES {
        let (rows, cols) = (1 + rng.below(6), 1 + rng.below(6));
        let b: Grid = (0..rows)
            .map(|_| (0..cols).map(|_| b"XOO"[rng.below(3)]).collect())
            .collect();
        let mut got = b.clone();
        surrounded_regions(&mut got);
        assert_eq!(got, surrounded_oracle(&b), "{b:?}");
    }
    let mut b: Grid = ["XXXX", "XOOX", "XXOX", "XOXX"]
        .iter()
        .map(|s| s.bytes().collect())
        .collect();
    surrounded_regions(&mut b);
    let rows: Vec<String> = b
        .iter()
        .map(|r| String::from_utf8(r.clone()).unwrap())
        .collect();
    assert_eq!(rows, vec!["XXXX", "XXXX", "XXXX", "XOXX"]);
}

fn main() {
    let qs: [(&str, fn()); 2] = [("Q6", q6), ("Q7", q7)];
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
    fn q6_checks() {
        q6();
    }
    #[test]
    fn q7_checks() {
        q7();
    }

    // behaviour the header promises
    #[test]
    fn only_regions_touching_the_border_survive() {
        let mut b: Grid = ["XXXX", "XOOX", "XXOX", "XOXX"]
            .iter()
            .map(|r| r.bytes().collect())
            .collect();
        surrounded_regions(&mut b);
        let want: Grid = ["XXXX", "XXXX", "XXXX", "XOXX"]
            .iter()
            .map(|r| r.bytes().collect())
            .collect();
        assert_eq!(b, want);
        assert_eq!(pacific_atlantic(&[vec![7]]), vec![(0, 0)]);
    }
}
