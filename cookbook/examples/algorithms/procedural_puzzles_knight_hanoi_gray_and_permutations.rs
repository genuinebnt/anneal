//! RECIPE 6060 (algorithms): knight's tours by Warnsdorff's rule, towers of Hanoi, Gray codes, and permutation and combination generators.
//! LEVEL: advanced
//! Use in: combinatorial search, enumerating permutations and subsets in brute force, algorithm interviews.   Run: cargo run --release --example procedural_puzzles_knight_hanoi_gray_and_permutations
//! COMMON USES: enumerating permutations/subsets in brute-force search, Gray codes in rotary encoders and Karnaugh maps,
//!   heuristic search with a fewest-choices-first rule.
#![allow(dead_code)]
//!
//! Each section is a small, classic algorithm with a SELF-CHECK that does not trust the algorithm.
//! Knight's tours are re-walked; Hanoi, Gray codes and permutation generators are checked against their defining
//! properties.
//!
//! THE SET: the puzzle sections are split by topic, one file each. Sections keep their numbers, so "section 4" means that
//! section, in whichever file holds it:
//!   procedural_puzzles                                     1 mazes: four generators, a spanning-tree check, BFS and A*
//!   procedural_puzzles_sudoku_and_queens                   2 Sudoku by Dancing Links and backtracking, 3 N-queens
//!   procedural_puzzles_wfc_and_islands                     4 wave function collapse, 5 flood fill and union-find
//!   procedural_puzzles_knight_hanoi_gray_and_permutations  6 knight's tour, 7 Hanoi, 8 Gray codes, 9 permutations
//! The generator a file needs starts at a fixed state: the one the earlier sections leave behind in the full run, so
//! the mazes, maps and tours printed stay as they were before the split.

use std::collections::BTreeSet;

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

// ---------------- 6. knight's tour ----------------
fn knight_moves(p: (i32, i32), n: i32) -> Vec<(i32, i32)> {
    [
        (1, 2),
        (2, 1),
        (2, -1),
        (1, -2),
        (-1, -2),
        (-2, -1),
        (-2, 1),
        (-1, 2),
    ]
    .iter()
    .map(|d| (p.0 + d.0, p.1 + d.1))
    .filter(|q| q.0 >= 0 && q.1 >= 0 && q.0 < n && q.1 < n)
    .collect()
}
fn warnsdorff(n: i32, start: (i32, i32), rng: &mut Rng) -> Option<Vec<(i32, i32)>> {
    let mut seen = vec![vec![false; n as usize]; n as usize];
    let (mut cur, mut path) = (start, vec![start]);
    seen[start.1 as usize][start.0 as usize] = true;
    for _ in 1..n * n {
        let opts: Vec<((i32, i32), usize)> = knight_moves(cur, n)
            .into_iter()
            .filter(|q| !seen[q.1 as usize][q.0 as usize])
            .map(|q| {
                (
                    q,
                    knight_moves(q, n)
                        .iter()
                        .filter(|r| !seen[r.1 as usize][r.0 as usize])
                        .count(),
                )
            })
            .collect();
        let best = opts.iter().map(|o| o.1).min()?; // None => stuck
        let ties: Vec<_> = opts.iter().filter(|o| o.1 == best).collect();
        cur = ties[rng.below(ties.len())].0;
        seen[cur.1 as usize][cur.0 as usize] = true;
        path.push(cur);
    }
    Some(path)
}
fn knight_section(rng: &mut Rng) {
    let mut total_tries = 0;
    let mut sample = None;
    for sx in 0..8 {
        for sy in 0..8 {
            let tour = loop {
                total_tries += 1;
                if let Some(t) = warnsdorff(8, (sx, sy), rng) {
                    break t;
                }
            };
            let set: BTreeSet<_> = tour.iter().collect();
            assert!(
                tour.len() == 64
                    && set.len() == 64
                    && tour
                        .windows(2)
                        .all(|w| knight_moves(w[0], 8).contains(&w[1]))
            );
            if (sx, sy) == (0, 0) {
                sample = Some(tour);
            }
        }
    }
    println!(
        "6. knight's tour (Warnsdorff, fewest-onward-moves first): all 64 start squares tour the board ({total_tries} attempts total); from a1:"
    );
    let mut b = [[0; 8]; 8];
    for (i, p) in sample.unwrap().iter().enumerate() {
        b[p.1 as usize][p.0 as usize] = i + 1;
    }
    for row in b {
        println!(
            "   {}",
            row.iter().map(|v| format!("{v:>3}")).collect::<String>()
        );
    }
}

// ---------------- 7. hanoi, 8. gray ----------------
fn hanoi(n: u32, from: usize, to: usize, via: usize, out: &mut Vec<(u32, usize, usize)>) {
    if n == 0 {
        return;
    }
    hanoi(n - 1, from, via, to, out);
    out.push((n, from, to));
    hanoi(n - 1, via, to, from, out);
}
fn draw_pegs(p: &[Vec<u32>; 3], n: u32) {
    for level in (0..n as usize).rev() {
        let row: Vec<String> = p
            .iter()
            .map(|peg| {
                let d = peg.get(level).copied().unwrap_or(0) as usize;
                format!(
                    "{:^width$}",
                    format!("{}|{}", "=".repeat(d), "=".repeat(d)),
                    width = 2 * n as usize + 3
                )
            })
            .collect();
        println!("   {}", row.join(" "));
    }
}
fn hanoi_gray_section() {
    for n in 1..=16u32 {
        let mut moves = Vec::new();
        hanoi(n, 0, 2, 1, &mut moves);
        assert_eq!(moves.len(), (1usize << n) - 1);
        let mut pegs: [Vec<u32>; 3] = [(1..=n).rev().collect(), vec![], vec![]];
        for &(d, f, t) in &moves {
            assert_eq!(pegs[f].pop(), Some(d), "moves the top disk");
            assert!(
                pegs[t].last().is_none_or(|&top| top > d),
                "never a big disk onto a small one"
            );
            pegs[t].push(d);
        }
        assert!(pegs[0].is_empty() && pegs[1].is_empty() && pegs[2].len() == n as usize);
    }
    println!(
        "7. Hanoi: 2^n-1 legal moves verified for n=1..16. Start and finish for n=4 (15 moves):"
    );
    let mut pegs: [Vec<u32>; 3] = [vec![4, 3, 2, 1], vec![], vec![]];
    draw_pegs(&pegs, 4);
    let mut m = Vec::new();
    hanoi(4, 0, 2, 1, &mut m);
    for (d, f, t) in m {
        pegs[f].pop();
        pegs[t].push(d);
    }
    println!("   {}", "-".repeat(3 * (2 * 4 + 3) + 2));
    draw_pegs(&pegs, 4);

    for bits in 1..=16u32 {
        let codes: Vec<u32> = (0..1u32 << bits).map(|i| i ^ (i >> 1)).collect();
        assert!(codes.windows(2).all(|w| (w[0] ^ w[1]).count_ones() == 1));
        assert_eq!(
            (codes[0] ^ codes[codes.len() - 1]).count_ones(),
            1,
            "cyclic"
        );
        assert_eq!(codes.iter().collect::<BTreeSet<_>>().len(), codes.len());
        for (i, &g) in codes.iter().enumerate() {
            let (mut v, mut s) = (g, g >> 1);
            while s != 0 {
                v ^= s;
                s >>= 1;
            }
            assert_eq!(v as usize, i, "inverse by prefix xor");
        }
    }
    println!(
        "8. Gray codes: single-bit steps, cyclic, bijective, invertible for 1..16 bits. 3-bit: {}",
        (0..8u32)
            .map(|i| format!("{:03b}", i ^ (i >> 1)))
            .collect::<Vec<_>>()
            .join(" ")
    );
}

// ---------------- 9. permutations & combinations ----------------
#[allow(clippy::type_complexity)] // (permutation, the swap that made it)
fn heap_perms(n: usize) -> Vec<(Vec<usize>, Option<(usize, usize)>)> {
    let mut a: Vec<usize> = (0..n).collect();
    let mut out = vec![(a.clone(), None)];
    let mut c = vec![0; n];
    let mut i = 0;
    while i < n {
        if c[i] < i {
            let j = if i % 2 == 0 { 0 } else { c[i] };
            a.swap(j, i);
            out.push((a.clone(), Some((j, i))));
            c[i] += 1;
            i = 0;
        } else {
            c[i] = 0;
            i += 1;
        }
    }
    out
}
fn next_permutation<T: Ord>(v: &mut [T]) -> bool {
    let Some(i) = (1..v.len()).rev().find(|&i| v[i - 1] < v[i]) else {
        v.reverse(); // last permutation: wrap to the first, like C++ std::next_permutation
        return false;
    };
    let j = (i..v.len()).rev().find(|&j| v[j] > v[i - 1]).unwrap();
    v.swap(i - 1, j);
    v[i..].reverse();
    true
}
/// Gosper's hack: next integer with the same popcount.
#[allow(clippy::manual_isolate_lowest_one)] // the bit trick is the point
fn next_combination(x: u64) -> u64 {
    let c = x & x.wrapping_neg();
    let r = x + c;
    (((r ^ x) >> 2) / c) | r
}
fn perms_section() {
    let fact = |n: usize| (1..=n).product::<usize>();
    for n in 1..=7 {
        let hp = heap_perms(n);
        assert_eq!(hp.len(), fact(n));
        assert_eq!(
            hp.iter().map(|p| &p.0).collect::<BTreeSet<_>>().len(),
            fact(n),
            "all distinct"
        );
        assert!(
            hp.windows(2)
                .all(|w| w[0].0.iter().zip(&w[1].0).filter(|(a, b)| a != b).count() == 2),
            "each step is one swap"
        );
        let mut lex = Vec::new();
        let mut v: Vec<usize> = (0..n).collect();
        loop {
            lex.push(v.clone());
            if !next_permutation(&mut v) {
                break;
            }
        }
        assert_eq!(v, (0..n).collect::<Vec<_>>(), "wraps to the sorted order");
        let mut sorted: Vec<Vec<usize>> = hp.into_iter().map(|p| p.0).collect();
        sorted.sort();
        assert_eq!(lex, sorted, "next_permutation enumerates in sorted order");
    }
    let mut ms = vec![1, 1, 2, 2, 3];
    let mut count = 1;
    while next_permutation(&mut ms) {
        count += 1;
    }
    assert_eq!(count, 30, "5!/(2!2!1!) distinct arrangements of a multiset");
    for n in 1..=16u32 {
        for k in 0..=n {
            let mut x = (1u64 << k) - 1;
            let mut cnt = 0u64;
            while x < 1 << n {
                assert_eq!(x.count_ones(), k);
                cnt += 1;
                if k == 0 {
                    break;
                }
                x = next_combination(x);
            }
            let binom = (0..k as u64).fold(1u64, |b, i| b * (n as u64 - i) / (i + 1));
            assert_eq!(cnt, binom, "C({n},{k})");
        }
    }
    println!(
        "9. permutations: Heap's (one swap per step, all n! distinct) and lexicographic next_permutation agree for n<=7; multiset count 30; Gosper's hack counts C(n,k) for n<=16"
    );
    let h = heap_perms(3);
    println!(
        "   Heap's algorithm n=3: {}",
        h.iter()
            .map(|(p, s)| format!(
                "{}{}",
                p.iter().map(|d| d.to_string()).collect::<String>(),
                s.map_or(String::new(), |(a, b)| format!("(swap {a},{b})"))
            ))
            .collect::<Vec<_>>()
            .join(" -> ")
    );
    println!("   3-subsets of 5 as bitmasks: {}", {
        let mut x = 0b111u64;
        let mut v = vec![];
        while x < 32 {
            v.push(format!("{x:05b}"));
            x = next_combination(x);
        }
        v.join(" ")
    });
}

fn main() {
    // A fixed starting state: the one the earlier sections leave behind in the full run,
    // so the printed numbers stay as they were.
    let mut rng = Rng(0x853e_6ddb_0f0e_1f0c);
    knight_section(&mut rng);
    hanoi_gray_section();
    perms_section();
    println!("all puzzle checks passed");
}
