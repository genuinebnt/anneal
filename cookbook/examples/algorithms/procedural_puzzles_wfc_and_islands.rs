//! RECIPE 6059 (algorithms): wave function collapse on a pipe tileset, and flood fill cross-checked against union-find, with ASCII maps.
//! LEVEL: advanced
//! Use in: procedural content generation, constraint propagation, connected components on grids.   Run: cargo run --release --example procedural_puzzles_wfc_and_islands
//! COMMON USES: constraint propagation in procedural content (wave function collapse), flood fill/connected components in
//!   image processing and paint tools, counting islands in a grid map.
#![allow(dead_code)]
//!
//! Each section is a small, classic algorithm with a SELF-CHECK that does not trust the algorithm.
//! WFC output is re-checked cell by cell against the adjacency rules; flood fill is cross-checked against union-find.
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
//! Read: https://en.wikipedia.org/wiki/Wave_function_collapse
//! Read: https://cp-algorithms.com/data_structures/disjoint_set_union.html

use std::collections::VecDeque;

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

// ---------------- 4. wave function collapse ----------------
// sockets [N, E, S, W]: 1 = a pipe leaves through that side
const TILES: [(char, [u8; 4], u32); 12] = [
    (' ', [0, 0, 0, 0], 5),
    ('─', [0, 1, 0, 1], 2),
    ('│', [1, 0, 1, 0], 2),
    ('┌', [0, 1, 1, 0], 1),
    ('┐', [0, 0, 1, 1], 1),
    ('└', [1, 1, 0, 0], 1),
    ('┘', [1, 0, 0, 1], 1),
    ('├', [1, 1, 1, 0], 1),
    ('┤', [1, 0, 1, 1], 1),
    ('┬', [0, 1, 1, 1], 1),
    ('┴', [1, 1, 0, 1], 1),
    ('┼', [1, 1, 1, 1], 1),
];
const DIRS: [(i32, i32); 4] = [(0, -1), (1, 0), (0, 1), (-1, 0)]; // N E S W
#[allow(clippy::needless_range_loop)] // the loops follow the grid indices
fn compat() -> [[u16; 12]; 4] {
    let mut c = [[0u16; 12]; 4];
    for d in 0..4 {
        for t in 0..12 {
            for u in 0..12 {
                if TILES[t].1[d] == TILES[u].1[(d + 2) % 4] {
                    c[d][t] |= 1 << u;
                }
            }
        }
    }
    c
}
fn propagate(
    dom: &mut [u16],
    w: usize,
    h: usize,
    stack: &mut Vec<usize>,
    comp: &[[u16; 12]; 4],
) -> bool {
    while let Some(cell) = stack.pop() {
        for (d, (dx, dy)) in DIRS.iter().enumerate() {
            let (nx, ny) = ((cell % w) as i32 + dx, (cell / w) as i32 + dy);
            if nx < 0 || ny < 0 || nx >= w as i32 || ny >= h as i32 {
                continue;
            }
            let nb = ny as usize * w + nx as usize;
            let allowed = (0..12)
                .filter(|&t| dom[cell] >> t & 1 == 1)
                .fold(0u16, |m, t| m | comp[d][t]);
            let new = dom[nb] & allowed;
            if new != dom[nb] {
                if new == 0 {
                    return false; // contradiction
                }
                dom[nb] = new;
                stack.push(nb);
            }
        }
    }
    true
}
/// Returns the tiles and the number of restarts it took.
fn wfc(w: usize, h: usize, rng: &mut Rng) -> (Vec<usize>, usize) {
    let comp = compat();
    'restart: for restarts in 0.. {
        let mut dom = vec![0xFFFu16; w * h];
        for (cell, dm) in dom.iter_mut().enumerate() {
            let (x, y) = (cell % w, cell / w);
            for (d, edge) in [(0, y == 0), (1, x == w - 1), (2, y == h - 1), (3, x == 0)] {
                if edge {
                    *dm &= (0..12)
                        .filter(|&t| TILES[t].1[d] == 0)
                        .fold(0u16, |m, t| m | 1 << t);
                }
            }
        }
        if !propagate(&mut dom, w, h, &mut (0..w * h).collect(), &comp) {
            continue;
        }
        loop {
            // lowest-entropy cell (fewest options), random tie-break
            let open: Vec<usize> = (0..w * h).filter(|&i| dom[i].count_ones() > 1).collect();
            let Some(min) = open.iter().map(|&i| dom[i].count_ones()).min() else {
                return (
                    dom.iter().map(|d| d.trailing_zeros() as usize).collect(),
                    restarts,
                );
            };
            let cands: Vec<usize> = open
                .into_iter()
                .filter(|&i| dom[i].count_ones() == min)
                .collect();
            let cell = cands[rng.below(cands.len())];
            let opts: Vec<usize> = (0..12).filter(|&t| dom[cell] >> t & 1 == 1).collect();
            let total: u32 = opts.iter().map(|&t| TILES[t].2).sum();
            let mut roll = rng.below(total as usize) as u32;
            let pick = *opts
                .iter()
                .find(|&&t| {
                    if roll < TILES[t].2 {
                        true
                    } else {
                        roll -= TILES[t].2;
                        false
                    }
                })
                .unwrap();
            dom[cell] = 1 << pick;
            if !propagate(&mut dom, w, h, &mut vec![cell], &comp) {
                continue 'restart;
            }
        }
    }
    unreachable!()
}
fn wfc_section(rng: &mut Rng) {
    let (mut restarts, mut last) = (0, (Vec::new(), 0, 0));
    for i in 0..60 {
        let (w, h) = (6 + i % 12, 4 + i % 7);
        let (t, r) = wfc(w, h, rng);
        restarts += r;
        for y in 0..h {
            for x in 0..w {
                let s = TILES[t[y * w + x]].1;
                assert!(
                    x + 1 == w && s[1] == 0 || x + 1 < w && s[1] == TILES[t[y * w + x + 1]].1[3],
                    "E-W socket match"
                );
                assert!(
                    y + 1 == h && s[2] == 0 || y + 1 < h && s[2] == TILES[t[(y + 1) * w + x]].1[0],
                    "N-S socket match"
                );
                assert!(x > 0 || s[3] == 0);
                assert!(y > 0 || s[0] == 0);
            }
        }
        last = (t, w, h);
    }
    println!(
        "4. wave function collapse: 60 pipe maps (sockets re-verified independently), {restarts} restarts after contradictions; last map:"
    );
    for y in 0..last.2 {
        println!(
            "   {}",
            (0..last.1)
                .map(|x| TILES[last.0[y * last.1 + x]].0)
                .collect::<String>()
        );
    }
}

// ---------------- 5. islands ----------------
fn islands_bfs(g: &[Vec<bool>]) -> (usize, Vec<Vec<usize>>) {
    let (h, w) = (g.len(), g[0].len());
    let mut label = vec![vec![0usize; w]; h];
    let mut n = 0;
    for y in 0..h {
        for x in 0..w {
            if g[y][x] && label[y][x] == 0 {
                n += 1;
                label[y][x] = n;
                let mut q = VecDeque::from([(x, y)]);
                while let Some((cx, cy)) = q.pop_front() {
                    for (dx, dy) in [(0i32, 1i32), (1, 0), (0, -1), (-1, 0)] {
                        let (nx, ny) = (cx as i32 + dx, cy as i32 + dy);
                        if nx >= 0
                            && ny >= 0
                            && (nx as usize) < w
                            && (ny as usize) < h
                            && g[ny as usize][nx as usize]
                            && label[ny as usize][nx as usize] == 0
                        {
                            label[ny as usize][nx as usize] = n;
                            q.push_back((nx as usize, ny as usize));
                        }
                    }
                }
            }
        }
    }
    (n, label)
}
fn islands_dsu(g: &[Vec<bool>]) -> usize {
    let (h, w) = (g.len(), g[0].len());
    let mut d = Dsu::new(w * h);
    let mut land = 0;
    for y in 0..h {
        for x in 0..w {
            if g[y][x] {
                land += 1;
                if x + 1 < w && g[y][x + 1] {
                    d.union(y * w + x, y * w + x + 1);
                }
                if y + 1 < h && g[y + 1][x] {
                    d.union(y * w + x, (y + 1) * w + x);
                }
            }
        }
    }
    d.sets - (w * h - land) // every water cell is its own singleton set
}
fn islands_section(rng: &mut Rng) {
    for _ in 0..300 {
        let (w, h) = (1 + rng.below(30), 1 + rng.below(20));
        let g: Vec<Vec<bool>> = (0..h)
            .map(|_| (0..w).map(|_| rng.below(100) < 45).collect())
            .collect();
        assert_eq!(islands_bfs(&g).0, islands_dsu(&g));
    }
    let g: Vec<Vec<bool>> = (0..10)
        .map(|_| (0..44).map(|_| rng.below(100) < 42).collect())
        .collect();
    let (n, label) = islands_bfs(&g);
    assert_eq!(n, islands_dsu(&g));
    println!("5. flood fill == union-find on 300 random grids; this 44x10 map has {n} islands:");
    for row in &label {
        println!(
            "   {}",
            row.iter()
                .map(|&l| if l == 0 {
                    '~'
                } else {
                    (b'a' + ((l - 1) % 26) as u8) as char
                })
                .collect::<String>()
        );
    }
}

fn main() {
    // A fixed starting state: the one the earlier sections leave behind in the full run,
    // so the printed numbers stay as they were.
    let mut rng = Rng(0x8879_db4f_d995_0762);
    wfc_section(&mut rng);
    islands_section(&mut rng);
    println!("all WFC and island checks passed");
}
