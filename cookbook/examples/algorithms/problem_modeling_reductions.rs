//! RECIPE 278 (algorithms): problem modeling by reduction (Skiena): puzzles as shortest paths (water jugs, the 8-puzzle by BFS, the 15-puzzle by IDA*).
//! LEVEL: advanced
//! Use in: turning a real problem you have never seen into a classic one you already own; interview and contest modeling.   Run: cargo run --release --example problem_modeling_reductions
#![allow(dead_code)]
//!
//! WHAT: Skiena's central advice (The Algorithm Design Manual, ch. 10 "modeling" and the catalog): you rarely invent an
//! algorithm; you RECOGNISE the problem as a known one in disguise and reduce to it. Each section of the set states the
//! reduction, solves it with a small re-implemented classic, and checks against an independent oracle or known answer.
//!  (a) PUZZLES AS SHORTEST PATHS: states are nodes, legal moves are edges. Water jugs and the 8-puzzle by BFS (the whole
//!      8-puzzle graph: 181440 states, diameter 31); the 15-puzzle by IDA* with the Manhattan-distance heuristic on
//!      instances scrambled by 25 random moves (solutions replayed and validated; BFS and IDA* agree on 8-puzzle).
//!  The other sections, (b) to (h), and a mini catalog ("if you see X, think Y") are in the files listed below.
//!
//! COMMON USES: sliding-puzzle and planning solvers (A*/IDA* over state graphs), shortest move sequences in games and
//! puzzles, reachability questions over a state space.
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
//! Read: The Art of Computer Programming Vol 4A for puzzles and backtracking

use std::collections::{HashMap, VecDeque};

struct Rng(u64);
impl Rng {
    fn new(seed: u64) -> Self {
        Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }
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
fn gcd(a: usize, b: usize) -> usize {
    if b == 0 { a } else { gcd(b, a % b) }
}

// ================================================================= (a) puzzles as shortest paths
/// Water jugs: min steps to get `target` litres in either jug, or None.
#[allow(clippy::map_entry)] // check, then insert: the BFS step as the text describes it
fn water_jug(ca: usize, cb: usize, target: usize) -> Option<(usize, Vec<(usize, usize)>)> {
    let mut parent: HashMap<(usize, usize), (usize, usize)> = HashMap::new();
    let mut q = VecDeque::from([(0usize, 0usize)]);
    parent.insert((0, 0), (0, 0));
    while let Some((a, b)) = q.pop_front() {
        if a == target || b == target {
            let mut path = vec![(a, b)];
            let mut cur = (a, b);
            while cur != (0, 0) {
                cur = parent[&cur];
                path.push(cur);
            }
            path.reverse();
            return Some((path.len() - 1, path));
        }
        let pour_ab = a.min(cb - b);
        let pour_ba = b.min(ca - a);
        for next in [
            (ca, b),
            (a, cb),
            (0, b),
            (a, 0),
            (a - pour_ab, b + pour_ab),
            (a + pour_ba, b - pour_ba),
        ] {
            if !parent.contains_key(&next) {
                parent.insert(next, (a, b));
                q.push_back(next);
            }
        }
    }
    None
}

const DR: [i32; 4] = [-1, 1, 0, 0];
const DC: [i32; 4] = [0, 0, -1, 1];
fn goal_board(n: usize) -> Vec<u8> {
    (1..=(n * n) as u8)
        .map(|t| if t as usize == n * n { 0 } else { t })
        .collect()
}
/// Position the blank would reach moving in direction d, if legal.
fn blank_move(blank: usize, d: usize, n: usize) -> Option<usize> {
    let (r, c) = ((blank / n) as i32 + DR[d], (blank % n) as i32 + DC[d]);
    if r < 0 || c < 0 || r >= n as i32 || c >= n as i32 {
        None
    } else {
        Some(r as usize * n + c as usize)
    }
}
fn scramble(n: usize, moves: usize, rng: &mut Rng) -> Vec<u8> {
    let mut b = goal_board(n);
    let (mut blank, mut last) = (n * n - 1, 4usize);
    for _ in 0..moves {
        loop {
            let d = rng.below(4) as usize;
            if last < 4 && d == last ^ 1 {
                continue;
            }
            if let Some(nb) = blank_move(blank, d, n) {
                b.swap(blank, nb);
                blank = nb;
                last = d;
                break;
            }
        }
    }
    b
}
fn encode(b: &[u8]) -> u64 {
    b.iter().fold(0, |k, &t| k << 4 | t as u64)
}
/// BFS over the entire 8-puzzle graph from the goal: distance of every reachable state.
#[allow(clippy::map_entry)] // check, then insert: the BFS step as the text describes it
fn bfs_table_8() -> HashMap<u64, u8> {
    let mut dist = HashMap::new();
    let g = goal_board(3);
    dist.insert(encode(&g), 0u8);
    let mut q = VecDeque::from([g]);
    while let Some(b) = q.pop_front() {
        let d = dist[&encode(&b)];
        let blank = b.iter().position(|&t| t == 0).unwrap();
        for dir in 0..4 {
            if let Some(nb) = blank_move(blank, dir, 3) {
                let mut nbd = b.clone();
                nbd.swap(blank, nb);
                if !dist.contains_key(&encode(&nbd)) {
                    dist.insert(encode(&nbd), d + 1);
                    q.push_back(nbd);
                }
            }
        }
    }
    dist
}
fn manhattan(tile: u8, pos: usize, n: usize) -> usize {
    let g = tile as usize - 1;
    (pos / n).abs_diff(g / n) + (pos % n).abs_diff(g % n)
}
fn total_manhattan(b: &[u8], n: usize) -> usize {
    b.iter()
        .enumerate()
        .filter(|&(_, &t)| t != 0)
        .map(|(p, &t)| manhattan(t, p, n))
        .sum()
}
struct Ida {
    n: usize,
    path: Vec<usize>,
    nodes: u64,
}
impl Ida {
    /// Returns (found, smallest f that exceeded the bound).
    fn dfs(
        &mut self,
        b: &mut Vec<u8>,
        blank: usize,
        g: usize,
        h: usize,
        bound: usize,
        last: usize,
    ) -> (bool, usize) {
        let f = g + h;
        if f > bound {
            return (false, f);
        }
        if h == 0 {
            return (true, f);
        }
        self.nodes += 1;
        let mut next_bound = usize::MAX;
        for d in 0..4 {
            if last < 4 && d == last ^ 1 {
                continue;
            }
            let Some(nb) = blank_move(blank, d, self.n) else {
                continue;
            };
            let tile = b[nb];
            let nh = h + manhattan(tile, blank, self.n) - manhattan(tile, nb, self.n);
            b.swap(blank, nb);
            self.path.push(d);
            let (found, t) = self.dfs(b, nb, g + 1, nh, bound, d);
            if found {
                return (true, t);
            }
            self.path.pop();
            b.swap(blank, nb);
            next_bound = next_bound.min(t);
        }
        (false, next_bound)
    }
}
/// Optimal solution (as blank directions) by iterative-deepening A* with the Manhattan heuristic.
fn ida_star(start: &[u8], n: usize) -> (Vec<usize>, u64) {
    let mut b = start.to_vec();
    let blank = b.iter().position(|&t| t == 0).unwrap();
    let mut ida = Ida {
        n,
        path: vec![],
        nodes: 0,
    };
    let mut bound = total_manhattan(&b, n);
    loop {
        let (found, next) = ida.dfs(&mut b, blank, 0, total_manhattan(start, n), bound, 4);
        if found {
            return (ida.path, ida.nodes);
        }
        bound = next;
    }
}
fn replay(start: &[u8], moves: &[usize], n: usize) -> Vec<u8> {
    let mut b = start.to_vec();
    let mut blank = b.iter().position(|&t| t == 0).unwrap();
    for &d in moves {
        let nb = blank_move(blank, d, n).expect("illegal move in solution");
        b.swap(blank, nb);
        blank = nb;
    }
    b
}

fn main() {
    let mut rng = Rng::new(278);

    // ---- (a) puzzles
    println!("== (a) puzzles as shortest paths");
    let (steps, path) = water_jug(3, 5, 4).unwrap();
    assert_eq!(steps, 6);
    println!("  jugs 3/5 -> 4 litres in {steps} steps: {path:?}");
    for ca in 1..=12 {
        for cb in 1..=12 {
            for t in 0..=12 {
                let reachable = t <= ca.max(cb) && t % gcd(ca, cb) == 0;
                assert_eq!(
                    water_jug(ca, cb, t).is_some(),
                    reachable,
                    "jugs {ca} {cb} target {t}"
                );
            }
        }
    }
    let table = bfs_table_8();
    let diameter = *table.values().max().unwrap();
    println!(
        "  8-puzzle graph: {} reachable states (9!/2 = 181440), diameter {diameter}",
        table.len()
    );
    assert_eq!((table.len(), diameter), (181_440, 31));
    let mut nodes8 = 0;
    for _ in 0..200 {
        let b = scramble(3, 40, &mut rng);
        let (sol, nodes) = ida_star(&b, 3);
        nodes8 += nodes;
        assert_eq!(
            sol.len() as u8,
            table[&encode(&b)],
            "IDA* and BFS must agree"
        );
        assert_eq!(replay(&b, &sol, 3), goal_board(3));
    }
    println!(
        "  IDA*(Manhattan) length == BFS distance on 200 scrambled 8-puzzles ({:.0} nodes each)",
        nodes8 as f64 / 200.0
    );
    let (mut lens, mut nodes15) = (vec![], 0);
    for _ in 0..10 {
        let b = scramble(4, 25, &mut rng);
        let (sol, nodes) = ida_star(&b, 4);
        assert_eq!(replay(&b, &sol, 4), goal_board(4), "invalid solution");
        assert!(
            sol.len() <= 25 && sol.len() % 2 == 25 % 2,
            "parity: each move flips the blank colour"
        );
        lens.push(sol.len());
        nodes15 += nodes;
    }
    println!(
        "  15-puzzle, 10 instances scrambled by 25 moves: optimal lengths {lens:?}, {nodes15} IDA* nodes total"
    );
    println!("all puzzle reductions verified");
}
