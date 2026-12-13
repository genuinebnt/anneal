//! RECIPE 6058 (algorithms): Sudoku by Dancing Links and by backtracking, and N-queens counted against the known sequence, with ASCII pictures.
//! LEVEL: advanced
//! Use in: constraint solving, exact cover problems, combinatorial search, algorithm interviews.   Run: cargo run --release --example procedural_puzzles_sudoku_and_queens
//! COMMON USES: puzzle apps and solvers (exact cover with Dancing Links), constraint satisfaction by backtracking, counting
//!   solutions to check a puzzle has exactly one.
#![allow(dead_code)]
//!
//! Each section is a small, classic algorithm with a SELF-CHECK that does not trust the algorithm.
//! Sudoku solutions are validated and solver counts are cross-checked between Dancing Links and a backtracker; N-queens
//! counts must equal the known sequence.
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
//! Read: https://en.wikipedia.org/wiki/Dancing_Links

// ---------------- 2. sudoku ----------------
/// Dancing Links (Knuth's Algorithm X) for exact cover.
struct Dlx {
    l: Vec<usize>,
    r: Vec<usize>,
    u: Vec<usize>,
    d: Vec<usize>,
    col: Vec<usize>,
    size: Vec<usize>,
    row: Vec<usize>,
}
impl Dlx {
    fn new(cols: usize) -> Self {
        let mut x = Dlx {
            l: vec![],
            r: vec![],
            u: vec![],
            d: vec![],
            col: vec![],
            size: vec![0; cols + 1],
            row: vec![],
        };
        for i in 0..=cols {
            x.l.push(if i == 0 { cols } else { i - 1 });
            x.r.push(if i == cols { 0 } else { i + 1 });
            x.u.push(i);
            x.d.push(i);
            x.col.push(i);
            x.row.push(usize::MAX);
        }
        x
    }
    fn add_row(&mut self, id: usize, cols: &[usize]) {
        let mut first = usize::MAX;
        for &c in cols {
            let (n, h) = (self.l.len(), c + 1);
            self.col.push(h);
            self.row.push(id);
            self.u.push(self.u[h]);
            self.d.push(h);
            let up = self.u[h];
            self.d[up] = n;
            self.u[h] = n;
            self.size[h] += 1;
            if first == usize::MAX {
                self.l.push(n);
                self.r.push(n);
                first = n;
            } else {
                let last = self.l[first];
                self.l.push(last);
                self.r.push(first);
                self.r[last] = n;
                self.l[first] = n;
            }
        }
    }
    fn cover(&mut self, c: usize) {
        let (lc, rc) = (self.l[c], self.r[c]);
        self.r[lc] = rc;
        self.l[rc] = lc;
        let mut i = self.d[c];
        while i != c {
            let mut j = self.r[i];
            while j != i {
                let (uj, dj) = (self.u[j], self.d[j]);
                self.d[uj] = dj;
                self.u[dj] = uj;
                self.size[self.col[j]] -= 1;
                j = self.r[j];
            }
            i = self.d[i];
        }
    }
    fn uncover(&mut self, c: usize) {
        let mut i = self.u[c];
        while i != c {
            let mut j = self.l[i];
            while j != i {
                self.size[self.col[j]] += 1;
                let (uj, dj) = (self.u[j], self.d[j]);
                self.d[uj] = j;
                self.u[dj] = j;
                j = self.l[j];
            }
            i = self.u[i];
        }
        let (lc, rc) = (self.l[c], self.r[c]);
        self.r[lc] = c;
        self.l[rc] = c;
    }
    fn search(
        &mut self,
        sol: &mut Vec<usize>,
        limit: usize,
        count: &mut usize,
        first: &mut Option<Vec<usize>>,
    ) {
        if self.r[0] == 0 {
            *count += 1;
            first.get_or_insert_with(|| sol.clone());
            return;
        }
        let (mut c, mut j) = (self.r[0], self.r[0]);
        while j != 0 {
            if self.size[j] < self.size[c] {
                c = j; // Knuth's S heuristic: branch on the column with fewest candidates
            }
            j = self.r[j];
        }
        if self.size[c] == 0 {
            return;
        }
        self.cover(c);
        let mut rr = self.d[c];
        while rr != c {
            sol.push(self.row[rr]);
            let mut j = self.r[rr];
            while j != rr {
                self.cover(self.col[j]);
                j = self.r[j];
            }
            self.search(sol, limit, count, first);
            let mut j = self.l[rr];
            while j != rr {
                self.uncover(self.col[j]);
                j = self.l[j];
            }
            sol.pop();
            if *count >= limit {
                break;
            }
            rr = self.d[rr];
        }
        self.uncover(c);
    }
}
type Grid = [u8; 81];
fn parse(s: &str) -> Grid {
    let mut g = [0; 81];
    for (i, ch) in s.bytes().enumerate() {
        g[i] = ch - b'0';
    }
    g
}
/// Returns (number of solutions up to `limit`, first solution).
fn sudoku_dlx(g: &Grid, limit: usize) -> (usize, Option<Grid>) {
    let mut x = Dlx::new(324);
    for r in 0..9 {
        for c in 0..9 {
            for d in 0..9 {
                let given = g[r * 9 + c];
                if given == 0 || given as usize == d + 1 {
                    x.add_row(
                        r * 81 + c * 9 + d,
                        &[
                            r * 9 + c,
                            81 + r * 9 + d,
                            162 + c * 9 + d,
                            243 + ((r / 3) * 3 + c / 3) * 9 + d,
                        ],
                    );
                }
            }
        }
    }
    let (mut count, mut first) = (0, None);
    x.search(&mut Vec::new(), limit, &mut count, &mut first);
    let grid = first.map(|rows| {
        let mut out = [0u8; 81];
        for id in rows {
            out[id / 9] = (id % 9) as u8 + 1;
        }
        out
    });
    (count, grid)
}
/// Plain backtracking with candidate bitmasks and "fewest candidates first".
#[allow(clippy::needless_range_loop)] // the loops follow the grid indices
fn sudoku_bt(g: &mut Grid, limit: usize, count: &mut usize, first: &mut Option<Grid>) {
    let mut best = (usize::MAX, 10u32, 0u16);
    for i in 0..81 {
        if g[i] == 0 {
            let mut used = 0u16;
            for k in 0..81 {
                let (same_row, same_col) = (k / 9 == i / 9, k % 9 == i % 9);
                let same_box = (k / 27, (k % 9) / 3) == (i / 27, (i % 9) / 3);
                if g[k] != 0 && (same_row || same_col || same_box) {
                    used |= 1 << g[k];
                }
            }
            let cand = !used & 0x3FE;
            if cand.count_ones() < best.1 {
                best = (i, cand.count_ones(), cand);
            }
        }
    }
    if best.0 == usize::MAX {
        *count += 1;
        first.get_or_insert(*g);
        return;
    }
    for d in 1..=9u8 {
        if best.2 >> d & 1 == 1 {
            g[best.0] = d;
            sudoku_bt(g, limit, count, first);
            g[best.0] = 0;
            if *count >= limit {
                return;
            }
        }
    }
}
fn valid_solution(g: &Grid, puzzle: &Grid) -> bool {
    let full = |it: &mut dyn Iterator<Item = usize>| it.fold(0u16, |m, i| m | 1 << g[i]) == 0x3FE;
    (0..9).all(|k| {
        full(&mut (0..9).map(|c| k * 9 + c))
            && full(&mut (0..9).map(|r| r * 9 + k))
            && full(&mut (0..9).map(|i| (k / 3 * 3 + i / 3) * 9 + k % 3 * 3 + i % 3))
    }) && (0..81).all(|i| puzzle[i] == 0 || puzzle[i] == g[i])
}
fn show_grid(g: &Grid) {
    for r in 0..9 {
        if r % 3 == 0 {
            println!("   +-------+-------+-------+");
        }
        let row: Vec<String> = (0..9)
            .map(|c| format!("{}{}", if c % 3 == 0 { "| " } else { "" }, g[r * 9 + c]))
            .collect();
        println!("   {} |", row.join(" "));
    }
    println!("   +-------+-------+-------+");
}
fn sudoku_section() {
    let puzzles = [
        "530070000600195000098000060800060003400803001700020006060000280000419005000080079",
        "800000000003600000070090200050007000000045700000100030001000068008500010090000400",
    ];
    let mut solved = Vec::new();
    for (k, s) in puzzles.iter().enumerate() {
        let p = parse(s);
        let (n, sol) = sudoku_dlx(&p, 2);
        let (mut count, mut first, mut q) = (0, None, p);
        sudoku_bt(&mut q, 2, &mut count, &mut first);
        let sol = sol.unwrap();
        assert!(n == 1 && count == 1, "unique solution by both solvers");
        assert!(
            valid_solution(&sol, &p) && valid_solution(&first.unwrap(), &p) && first == Some(sol)
        );
        println!(
            "2. sudoku #{k}: DLX and backtracker agree; solution valid ({} givens)",
            p.iter().filter(|&&v| v != 0).count()
        );
        solved.push(sol);
    }
    show_grid(&solved[0]);
    // a "deadly rectangle": blank four cells that can be swapped -> exactly two solutions
    let mut tested = false;
    'outer: for sol in &solved {
        for r0 in 0..9 {
            for r1 in r0 + 1..(r0 / 3 * 3 + 3) {
                for c0 in 0..9 {
                    for c1 in c0 + 1..9 {
                        if sol[r0 * 9 + c0] == sol[r1 * 9 + c1]
                            && sol[r0 * 9 + c1] == sol[r1 * 9 + c0]
                        {
                            let mut p = *sol;
                            for k in [r0 * 9 + c0, r0 * 9 + c1, r1 * 9 + c0, r1 * 9 + c1] {
                                p[k] = 0;
                            }
                            let (n, _) = sudoku_dlx(&p, 100);
                            let (mut cnt, mut first, mut q) = (0, None, p);
                            sudoku_bt(&mut q, 100, &mut cnt, &mut first);
                            assert_eq!((n, cnt), (2, 2));
                            println!(
                                "   deadly rectangle at rows {r0},{r1} cols {c0},{c1}: both solvers count exactly {n} solutions"
                            );
                            tested = true;
                            break 'outer;
                        }
                    }
                }
            }
        }
    }
    assert!(tested);
    let (n, g) = sudoku_dlx(&[0; 81], 1000);
    assert!(n == 1000 && valid_solution(&g.unwrap(), &[0; 81]));
    println!(
        "   empty grid: DLX stops at the 1000-solution cap (real count 6.67e21), first one valid"
    );
}

// ---------------- 3. n-queens ----------------
#[allow(clippy::manual_isolate_lowest_one)] // the bit trick is the point
fn queens(
    n: usize,
    cols: u32,
    d1: u32,
    d2: u32,
    row: usize,
    placed: &mut Vec<usize>,
    first: &mut Option<Vec<usize>>,
) -> u64 {
    if row == n {
        first.get_or_insert_with(|| placed.clone());
        return 1;
    }
    let mut free = !(cols | d1 | d2) & ((1 << n) - 1);
    let mut total = 0;
    while free != 0 {
        let bit = free & free.wrapping_neg(); // lowest set bit
        free ^= bit;
        placed.push(bit.trailing_zeros() as usize);
        total += queens(
            n,
            cols | bit,
            (d1 | bit) << 1,
            (d2 | bit) >> 1,
            row + 1,
            placed,
            first,
        );
        placed.pop();
    }
    total
}
#[allow(clippy::needless_range_loop)] // the loops follow the grid indices
fn queens_section() {
    let known = [1u64, 0, 0, 2, 10, 4, 40, 92, 352, 724];
    for (i, &want) in known.iter().enumerate() {
        assert_eq!(queens(i + 1, 0, 0, 0, 0, &mut Vec::new(), &mut None), want);
    }
    let (mut first, c12) = (None, queens(12, 0, 0, 0, 0, &mut Vec::new(), &mut None));
    assert_eq!(c12, 14200);
    queens(8, 0, 0, 0, 0, &mut Vec::new(), &mut first);
    let q = first.unwrap();
    assert!((0..8).all(|i| (i + 1..8).all(|j| q[i] != q[j] && q[i].abs_diff(q[j]) != j - i)));
    println!("3. n-queens counts n=1..10 = {known:?}, n=12 -> {c12}; first 8-queens solution:");
    for r in 0..8 {
        println!(
            "   {}",
            (0..8)
                .map(|c| if q[r] == c {
                    "Q"
                } else if (r + c) % 2 == 0 {
                    "."
                } else {
                    " "
                })
                .collect::<Vec<_>>()
                .join(" ")
        );
    }
}

fn main() {
    sudoku_section();
    queens_section();
    println!("all Sudoku and N-queens checks passed");
}
