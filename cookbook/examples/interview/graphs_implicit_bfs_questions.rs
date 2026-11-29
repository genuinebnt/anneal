//! RECIPE 4718 (interview): BFS over states you generate: Word Ladder (and bidirectional BFS), Open the Lock, Snakes and Ladders.
//! LEVEL: advanced
//! Use in: preparing for coding interviews; searching a graph that is never stored, only generated one neighbour at a time.   Run: cargo run --release --example graphs_implicit_bfs_questions
//! COMMON USES: on-sites, puzzle solvers, word games, shortest sequences of moves.
#![allow(dead_code)]
//! Read: https://www.techinterviewhandbook.org/grind75 , https://neetcode.io/practice , https://interviewing.io/rust-interview-questions , https://cp-algorithms.com/
//!
//! QUESTION BANK (a generator reads these lines; the graphs set below shares one numbering)
//! Q8. Word Ladder (BFS and bidirectional BFS). [Hard] [asked: very common]
//! Q10. Open the Lock (BFS over an implicit state graph). [Medium] [asked: common]
//! Q11. Snakes and Ladders (BFS with board numbering). [Medium] [asked: common]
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

use std::collections::{HashMap, HashSet, VecDeque};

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

// ================================================================================================
/// Q8. WORD LADDER. Shortest transformation from `begin` to `end` changing one letter at a time, every intermediate in the word list.
/// Return the NUMBER OF WORDS in the shortest sequence (0 if none).
///   hit -> cog, ["hot","dot","dog","lot","log","cog"] -> 5 (hit,hot,dot,dog,cog)
///
/// APPROACH. Words are nodes, one-letter difference is an edge; unit edges so BFS gives the shortest path. Comparing all pairs
/// is O(N^2 L). Faster: bucket words by WILDCARD PATTERN (`h*t`, `*ot`, `ho*`): words sharing a pattern are neighbours, so each
/// word touches only L buckets: O(N L^2). BIDIRECTIONAL BFS expands the smaller of two frontiers (one from each end) and stops when
/// they meet: the effective branching factor drops dramatically, from b^d to 2 b^(d/2).
/// RUST. Hold `&str` slices (lifetime `'a` tying begin, end and the list together) instead of cloning Strings; patterns are the only owned
/// strings. `HashSet<&str>` frontiers; swap the two with `std::mem::swap`. Remember the begin word need not be in the list but the end word must.
/// INTERVIEWER IS TESTING: pattern buckets, correct level counting, and bidirectional BFS as the follow-up.
fn patterns(w: &str) -> Vec<String> {
    (0..w.len())
        .map(|i| format!("{}*{}", &w[..i], &w[i + 1..]))
        .collect()
}
fn word_buckets<'a>(begin: &'a str, words: &[&'a str]) -> HashMap<String, Vec<&'a str>> {
    let mut b: HashMap<String, Vec<&'a str>> = HashMap::new();
    for &w in words.iter().chain(std::iter::once(&begin)) {
        for p in patterns(w) {
            b.entry(p).or_default().push(w);
        }
    }
    b
}
fn ladder_bfs<'a>(begin: &'a str, end: &'a str, words: &[&'a str]) -> usize {
    if !words.contains(&end) {
        return 0;
    }
    let buckets = word_buckets(begin, words);
    let mut seen: HashSet<&str> = HashSet::from([begin]);
    let mut q = VecDeque::from([(begin, 1usize)]);
    while let Some((w, d)) = q.pop_front() {
        if w == end {
            return d;
        }
        for p in patterns(w) {
            for &nb in buckets.get(&p).into_iter().flatten() {
                if seen.insert(nb) {
                    q.push_back((nb, d + 1));
                }
            }
        }
    }
    0
}
fn ladder_bidir<'a>(begin: &'a str, end: &'a str, words: &[&'a str]) -> usize {
    if !words.contains(&end) {
        return 0;
    }
    let buckets = word_buckets(begin, words);
    let (mut front, mut back): (HashSet<&str>, HashSet<&str>) =
        (HashSet::from([begin]), HashSet::from([end]));
    let mut seen: HashSet<&str> = HashSet::from([begin, end]);
    let mut steps = 1;
    while !front.is_empty() && !back.is_empty() {
        if front.len() > back.len() {
            std::mem::swap(&mut front, &mut back);
        }
        let mut next = HashSet::new();
        for &w in &front {
            for p in patterns(w) {
                for &nb in buckets.get(&p).into_iter().flatten() {
                    if back.contains(nb) {
                        return steps + 1;
                    }
                    if seen.insert(nb) {
                        next.insert(nb);
                    }
                }
            }
        }
        front = next;
        steps += 1;
    }
    0
}
fn ladder_oracle(begin: &str, end: &str, words: &[&str]) -> usize {
    let mut nodes: Vec<&str> = vec![begin];
    for w in words {
        if !nodes.contains(w) {
            nodes.push(w);
        }
    }
    let Some(target) = nodes.iter().position(|&w| w == end) else {
        return 0;
    };
    let diff1 = |a: &str, b: &str| a.bytes().zip(b.bytes()).filter(|(x, y)| x != y).count() == 1;
    let mut dist = vec![usize::MAX; nodes.len()];
    dist[0] = 1;
    loop {
        let mut changed = false;
        for i in 0..nodes.len() {
            for j in 0..nodes.len() {
                if dist[i] != usize::MAX && diff1(nodes[i], nodes[j]) && dist[i] + 1 < dist[j] {
                    dist[j] = dist[i] + 1;
                    changed = true;
                }
            }
        }
        if !changed {
            break;
        }
    }
    if dist[target] == usize::MAX {
        0
    } else {
        dist[target]
    }
}
fn q8() {
    let mut rng = Rng::new(8);
    let all: Vec<String> = (0..27)
        .map(|i| {
            [i / 9, (i / 3) % 3, i % 3]
                .iter()
                .map(|&d| (b'a' + d as u8) as char)
                .collect()
        })
        .collect();
    for _ in 0..CASES {
        let (b, e) = (rng.below(27), rng.below(27));
        if b == e {
            continue;
        }
        let mut list: Vec<&str> = all
            .iter()
            .map(String::as_str)
            .filter(|_| rng.below(3) != 0)
            .collect();
        rng.shuffle(&mut list);
        let (begin, end) = (all[b].as_str(), all[e].as_str());
        let want = ladder_oracle(begin, end, &list);
        assert_eq!(
            ladder_bfs(begin, end, &list),
            want,
            "{begin} {end} {list:?}"
        );
        assert_eq!(
            ladder_bidir(begin, end, &list),
            want,
            "{begin} {end} {list:?}"
        );
    }
    let list = ["hot", "dot", "dog", "lot", "log", "cog"];
    assert_eq!(ladder_bfs("hit", "cog", &list), 5);
    assert_eq!(ladder_bidir("hit", "cog", &list), 5);
    assert_eq!(
        ladder_bidir("hit", "cog", &["hot", "dot", "dog", "lot", "log"]),
        0
    );
}

// ================================================================================================
/// Q10. OPEN THE LOCK. A lock has w wheels (digits 0-9, wrapping). Start at "000..0"; one move turns one wheel one step either way.
/// Some combinations are DEADENDS (the lock jams if reached). Fewest moves to `target`, or -1.
///   deadends ["0201","0101","0102","1212","2002"], target "0202" -> 6;   deadends ["8888"], target "0009" -> 1
///
/// APPROACH. The state space is an implicit graph of 10^w nodes with 2w neighbours each. BFS from the start over states that are not
/// deadends; O(10^w * w). Encode a state as an integer (`digit * 10^i`) so visited is a flat `Vec<bool>`, not a hash set of strings.
/// Start itself a deadend -> impossible. Bidirectional BFS is a follow-up.
/// RUST. Rotating a digit: `(d + 1) % 10` and `(d + 9) % 10` (never `d - 1` on unsigned). `ns = s - d * p + nd * p`.
/// INTERVIEWER IS TESTING: implicit graph modelling, deadend start, target == start.
fn open_lock(deadends: &[&str], target: &str) -> Option<usize> {
    let w = target.len();
    let total = 10usize.pow(w as u32);
    let parse = |s: &str| s.parse::<usize>().unwrap();
    let mut dead = vec![false; total];
    for d in deadends {
        dead[parse(d)] = true;
    }
    if dead[0] {
        return None;
    }
    let t = parse(target);
    let mut dist = vec![usize::MAX; total];
    dist[0] = 0;
    let mut q = VecDeque::from([0usize]);
    while let Some(s) = q.pop_front() {
        if s == t {
            return Some(dist[s]);
        }
        for i in 0..w {
            let p = 10usize.pow(i as u32);
            let digit = (s / p) % 10;
            for nd in [(digit + 1) % 10, (digit + 9) % 10] {
                let ns = s - digit * p + nd * p;
                if !dead[ns] && dist[ns] == usize::MAX {
                    dist[ns] = dist[s] + 1;
                    q.push_back(ns);
                }
            }
        }
    }
    None
}
fn q10() {
    let mut rng = Rng::new(10);
    for _ in 0..CASES {
        // two wheels (100 states) so the relaxation oracle is cheap
        let dead_n = rng.below(40);
        let dead_s: Vec<String> = (0..dead_n)
            .map(|_| format!("{:02}", rng.below(100)))
            .collect();
        let dead: Vec<&str> = dead_s.iter().map(String::as_str).collect();
        let target = format!("{:02}", rng.below(100));
        let mut is_dead = [false; 100];
        dead.iter()
            .for_each(|d| is_dead[d.parse::<usize>().unwrap()] = true);
        let mut d = [usize::MAX; 100];
        if !is_dead[0] {
            d[0] = 0;
        }
        loop {
            let mut changed = false;
            for s in 0..100usize {
                if d[s] == usize::MAX {
                    continue;
                }
                let (tens, ones) = (s / 10, s % 10);
                for ns in [
                    ((tens + 1) % 10) * 10 + ones,
                    ((tens + 9) % 10) * 10 + ones,
                    tens * 10 + (ones + 1) % 10,
                    tens * 10 + (ones + 9) % 10,
                ] {
                    if !is_dead[ns] && d[s] + 1 < d[ns] {
                        d[ns] = d[s] + 1;
                        changed = true;
                    }
                }
            }
            if !changed {
                break;
            }
        }
        let t = target.parse::<usize>().unwrap();
        assert_eq!(
            open_lock(&dead, &target),
            (d[t] != usize::MAX).then_some(d[t]),
            "{dead:?} {target}"
        );
    }
    assert_eq!(
        open_lock(&["0201", "0101", "0102", "1212", "2002"], "0202"),
        Some(6)
    );
    assert_eq!(open_lock(&["8888"], "0009"), Some(1));
    assert_eq!(
        open_lock(
            &[
                "8887", "8889", "8878", "8898", "8788", "8988", "7888", "9888"
            ],
            "8888"
        ),
        None
    );
    assert_eq!(open_lock(&["0000"], "8888"), None);
}

// ================================================================================================
/// Q11. SNAKES AND LADDERS. n x n board numbered 1..n^2 in BOUSTROPHEDON order starting at the bottom-left (rows alternate direction).
/// Each cell holds -1 or a destination square. From square s roll 1-6 and move; landing on a snake/ladder takes you to its destination
/// (once; no chaining). Fewest rolls to reach square n^2, or -1.
///   the LeetCode 6x6 example -> 4
///
/// APPROACH. Squares are nodes, the six dice outcomes are edges: BFS over square numbers, O(n^2 * 6). The only hard part is mapping a
/// square number to (row, col): `r = (s - 1) / n` counted from the bottom, `c = (s - 1) % n`, and if r is odd the row runs
/// right-to-left (`c = n - 1 - c`); finally flip the row index to the top-based one.
/// RUST. Precompute a flat `Vec<i32>` `jump[s]` once so BFS never touches 2-D indices. Compare squares with `min(s + 6, n * n)`.
/// INTERVIEWER IS TESTING: the numbering conversion (draw it) and that a jump is applied exactly once.
fn square_to_cell(s: usize, n: usize) -> (usize, usize) {
    let from_bottom = (s - 1) / n;
    let mut col = (s - 1) % n;
    if from_bottom % 2 == 1 {
        col = n - 1 - col;
    }
    (n - 1 - from_bottom, col)
}
#[allow(clippy::needless_range_loop)] // the index names a cell in more than one place
fn snakes_and_ladders(board: &[Vec<i32>]) -> Option<usize> {
    let n = board.len();
    let goal = n * n;
    let mut jump = vec![0usize; goal + 1];
    for s in 1..=goal {
        let (r, c) = square_to_cell(s, n);
        jump[s] = if board[r][c] == -1 {
            s
        } else {
            board[r][c] as usize
        };
    }
    let mut dist = vec![usize::MAX; goal + 1];
    dist[1] = 0;
    let mut q = VecDeque::from([1usize]);
    while let Some(s) = q.pop_front() {
        if s == goal {
            return Some(dist[s]);
        }
        for next in s + 1..=(s + 6).min(goal) {
            let dest = jump[next];
            if dist[dest] == usize::MAX {
                dist[dest] = dist[s] + 1;
                q.push_back(dest);
            }
        }
    }
    (dist[goal] != usize::MAX).then_some(dist[goal])
}
fn q11() {
    let mut rng = Rng::new(11);
    for _ in 0..CASES {
        let n = 2 + rng.below(4);
        let mut board = vec![vec![-1i32; n]; n];
        for s in 2..n * n {
            if rng.below(4) == 0 {
                let (r, c) = square_to_cell(s, n);
                board[r][c] = 1 + rng.below(n * n) as i32;
            }
        }
        let goal = n * n;
        let mut d = vec![usize::MAX; goal + 1];
        d[1] = 0;
        loop {
            let mut changed = false;
            for s in 1..=goal {
                if d[s] == usize::MAX {
                    continue;
                }
                for roll in 1..=6 {
                    if s + roll > goal {
                        continue;
                    }
                    let (r, c) = square_to_cell(s + roll, n);
                    let dest = if board[r][c] == -1 {
                        s + roll
                    } else {
                        board[r][c] as usize
                    };
                    if d[s] + 1 < d[dest] {
                        d[dest] = d[s] + 1;
                        changed = true;
                    }
                }
            }
            if !changed {
                break;
            }
        }
        assert_eq!(
            snakes_and_ladders(&board),
            (d[goal] != usize::MAX).then_some(d[goal]),
            "{board:?}"
        );
    }
    let board = vec![
        vec![-1, -1, -1, -1, -1, -1],
        vec![-1, -1, -1, -1, -1, -1],
        vec![-1, -1, -1, -1, -1, -1],
        vec![-1, 35, -1, -1, 13, -1],
        vec![-1, -1, -1, -1, -1, -1],
        vec![-1, 15, -1, -1, -1, -1],
    ];
    assert_eq!(snakes_and_ladders(&board), Some(4));
    assert_eq!(square_to_cell(1, 6), (5, 0));
    assert_eq!(square_to_cell(7, 6), (4, 5));
}

fn main() {
    let qs: [(&str, fn()); 3] = [("Q8", q8), ("Q10", q10), ("Q11", q11)];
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
    fn q8_checks() {
        q8();
    }
    #[test]
    fn q10_checks() {
        q10();
    }
    #[test]
    fn q11_checks() {
        q11();
    }

    // behaviour the header promises
    #[test]
    fn implicit_bfs_on_the_classic_inputs() {
        let words = ["hot", "dot", "dog", "lot", "log", "cog"];
        assert_eq!(ladder_bfs("hit", "cog", &words), 5);
        assert_eq!(ladder_bidir("hit", "cog", &words), 5);
        assert_eq!(
            open_lock(&["0201", "0101", "0102", "1212", "2002"], "0202"),
            Some(6)
        );
        assert_eq!(open_lock(&["0000"], "8888"), None);
    }
}
