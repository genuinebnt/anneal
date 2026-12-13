//! RECIPE 5362 (algorithms): exchange arguments: Huffman coding, fractional vs 0/1 knapsack (and the half-approximation), and when greedy coin change is optimal.
//! LEVEL: intermediate
//! Use in: compression, resource allocation, payment and change-making code, interview "greedy" tags.   Run: cargo run --release --example greedy_and_interval_algorithms_exchange_arguments
//! COMMON USES: Huffman/prefix codes (DEFLATE, JPEG), filling a budget or a truck by value per weight, cash registers and coin systems.
#![allow(dead_code)]
//!
//! WHAT: three problems where the same exchange argument works, half works and fails. Section 7: Huffman is optimal because the two rarest
//! symbols can be assumed to be siblings at the deepest level. Section 8: greedy by value per weight is optimal for the FRACTIONAL knapsack and
//! loses for 0/1, which needs DP, though max(greedy prefix, best single item) is still at least half the optimum. Section 9: largest coin first is
//! optimal only for CANONICAL coin systems, and a counterexample, if any, lies below the sum of the two largest coins, so a DP up to that
//! bound decides it.
//! Every algorithm is checked against a brute-force or DP optimum on hundreds to thousands of seeded random instances. For
//! each classic trap, the plausible-but-wrong greedy runs on the same instances, so the program FINDS a counterexample (and
//! asserts that the correct greedy never loses). Seeing the failure is the point: "greedy works here" is a theorem, not a feeling.
//! The two proof templates: STAYS AHEAD (after each step greedy's partial solution is at least as good as any other) and
//! EXCHANGE (swap an optimal solution's first differing choice for greedy's without making it worse). The lead file of the
//! set, greedy_and_interval_algorithms.rs, explains both.
//!
//! THE SET: the greedy and interval sections are split by topic, one file each. Sections keep their numbers, so "section 3"
//! means that section, in whichever file holds it:
//!   greedy_and_interval_algorithms                       1 interval scheduling, 4 stabbing (minimum arrows)
//!   greedy_and_interval_algorithms_rooms_and_calendars   2 meeting rooms, 5 My Calendar I, II and III
//!   greedy_and_interval_algorithms_merge_and_sweep       3 merge, insert, intersect, 6 skyline and rectangle union
//!   greedy_and_interval_algorithms_exchange_arguments    7 Huffman, 8 fractional vs 0/1 knapsack, 9 coin systems
//!   greedy_and_interval_algorithms_deadlines             10 job sequencing (a matroid), 11 EDF and the task scheduler
//!   greedy_and_interval_algorithms_array_greedies        12 gas station, jumps, candy, cookies, queue, 13 monotonic stack
//!   greedy_and_interval_algorithms_graphs_and_set_cover  14 Kruskal, Prim and Dijkstra, 15 greedy set cover
//!
//! See also: examples/encoding_compression/compression_lz77_huffman.rs (Huffman inside a real compressor).
//! Read: Kleinberg and Tardos, Algorithm Design, chapter 4 (greedy): https://www.cs.princeton.edu/~wayne/kleinberg-tardos/pearson/04GreedyAlgorithms-2x2.pdf
//! Jeff Erickson, Algorithms, chapter 4 (greedy): https://jeffe.cs.illinois.edu/teaching/algorithms/book/04-greedy.pdf
//! (Kozen and Zaks on canonical coin systems are cited by title only: not opened here.)
//!
//! TRY NEXT:
//!   - [S] Predict, then measure: in `is_canonical`, how often does a random coin system of 3-5 coins (always containing 1) turn out NON-canonical? Count over 10,000 systems and compare with your guess.
//!   - [S] Break ties in `huffman_lengths` the other way. Do the code lengths change? Does the total cost? Explain with the exchange proof.
//!   - [M] Turn `canonical_codes` into an encoder and decoder for bytes, and round-trip 10,000 random strings.

use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap};

// =====================================================================================================================
// Plumbing.
// =====================================================================================================================
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
    fn range(&mut self, lo: i64, hi: i64) -> i64 {
        lo + (self.next() % (hi - lo + 1) as u64) as i64
    }
}

// =====================================================================================================================
// 7. Huffman coding. EXCHANGE PROOF: the two rarest symbols can be assumed to be siblings at the deepest level (swap them down; moving a rarer symbol deeper never costs more),
//    then merging them into one symbol of their summed weight reduces the problem by one symbol; repeat.
// =====================================================================================================================
fn huffman_lengths(w: &[u64]) -> (Vec<u32>, u64) {
    if w.len() == 1 {
        return (vec![0], 0);
    }
    let mut heap: BinaryHeap<Reverse<(u64, usize)>> = w
        .iter()
        .enumerate()
        .map(|(i, &x)| Reverse((x, i)))
        .collect();
    let mut members: Vec<Vec<usize>> = (0..w.len()).map(|i| vec![i]).collect(); // group id -> leaves
    let (mut len, mut cost) = (vec![0u32; w.len()], 0);
    while heap.len() > 1 {
        let Reverse((wa, a)) = heap.pop().unwrap();
        let Reverse((wb, b)) = heap.pop().unwrap();
        let mut merged = std::mem::take(&mut members[a]);
        merged.extend(std::mem::take(&mut members[b]));
        for &leaf in &merged {
            len[leaf] += 1; // every leaf under the new node gets one level deeper
        }
        cost += wa + wb; // total cost = sum of all internal node weights
        members.push(merged);
        heap.push(Reverse((wa + wb, members.len() - 1)));
    }
    (len, cost)
}
/// Canonical prefix codes from lengths (the DEFLATE scheme): shorter codes first, equal lengths in index order, each code = previous + 1, shifted when the length grows.
fn canonical_codes(len: &[u32]) -> Vec<(u64, u32)> {
    let mut idx: Vec<usize> = (0..len.len()).collect();
    idx.sort_by_key(|&i| (len[i], i));
    let mut codes = vec![(0, 0); len.len()];
    let (mut code, mut prev_len) = (0u64, 0u32);
    for (k, &i) in idx.iter().enumerate() {
        if k > 0 {
            code += 1;
        }
        code <<= len[i] - prev_len;
        prev_len = len[i];
        codes[i] = (code, len[i]);
    }
    codes
}
/// Oracle: the optimal prefix code corresponds to the cheapest sequence of pair merges; try every pair (memoised on the sorted multiset).
fn optimal_cost_brute(w: &[u64], memo: &mut HashMap<Vec<u64>, u64>) -> u64 {
    if w.len() <= 1 {
        return 0;
    }
    let mut key = w.to_vec();
    key.sort();
    if let Some(&c) = memo.get(&key) {
        return c;
    }
    let mut best = u64::MAX;
    for i in 0..key.len() {
        for j in i + 1..key.len() {
            let mut next: Vec<u64> = key
                .iter()
                .enumerate()
                .filter(|&(k, _)| k != i && k != j)
                .map(|(_, &x)| x)
                .collect();
            next.push(key[i] + key[j]);
            best = best.min(key[i] + key[j] + optimal_cost_brute(&next, memo));
        }
    }
    memo.insert(key, best);
    best
}
fn section7_huffman() {
    let mut r = Rng(0x40FF);
    let mut memo = HashMap::new();
    for _ in 0..600 {
        let n = 1 + r.below(7) as usize;
        let w: Vec<u64> = (0..n).map(|_| r.range(1, 30) as u64).collect();
        let (len, cost) = huffman_lengths(&w);
        assert_eq!(cost, optimal_cost_brute(&w, &mut memo), "{w:?}");
        assert_eq!(
            cost,
            w.iter().zip(&len).map(|(&x, &l)| x * l as u64).sum::<u64>()
        );
        if n > 1 {
            // Kraft equality: a FULL binary tree has sum 2^-len == 1 exactly.
            let max = *len.iter().max().unwrap();
            assert_eq!(
                len.iter().map(|&l| 1u64 << (max - l)).sum::<u64>(),
                1 << max
            );
            // Prefix-free: no code is a prefix of another.
            let codes = canonical_codes(&len);
            for (i, &(ci, li)) in codes.iter().enumerate() {
                for (j, &(cj, lj)) in codes.iter().enumerate() {
                    assert!(
                        i == j || li > lj || (cj >> (lj - li)) != ci,
                        "code {i} is a prefix of {j}"
                    );
                }
            }
            // Fixed-length coding is never better.
            let fixed = (usize::BITS - (n - 1).leading_zeros()) as u64;
            assert!(cost <= w.iter().sum::<u64>() * fixed);
        }
    }
    assert_eq!(
        huffman_lengths(&[1, 1, 2, 4, 8]).1,
        2 + 4 + 8 + 16,
        "Fibonacci-like weights give a maximally skewed tree"
    );
    println!(
        "7. huffman: cost equals the brute-force optimal merge order on 600 alphabets; Kraft equality and prefix-freeness hold"
    );
}

// =====================================================================================================================
// 8. Knapsack: FRACTIONAL (greedy by value/weight is optimal; exchange argument) vs 0/1 (greedy fails; DP; and the max(prefix, best single item) >= OPT/2 trick).
// =====================================================================================================================
fn fractional_knapsack(items: &[(u32, u32)], cap: u32) -> f64 {
    let mut v = items.to_vec();
    // Compare ratios by cross-multiplication in u64: no floating point in the comparator, no division by zero.
    v.sort_by(|a, b| (b.1 as u64 * a.0 as u64).cmp(&(a.1 as u64 * b.0 as u64)));
    let (mut left, mut total) = (cap, 0.0);
    for (w, val) in v {
        let take = w.min(left);
        total += val as f64 * take as f64 / w as f64;
        left -= take;
    }
    total
}
/// Oracle: with integer weights and integer capacity the fractional optimum only ever splits at unit boundaries, so it equals a 0/1 DP over unit pieces of value v/w.
fn fractional_oracle(items: &[(u32, u32)], cap: u32) -> f64 {
    let pieces: Vec<f64> = items
        .iter()
        .flat_map(|&(w, v)| std::iter::repeat_n(v as f64 / w as f64, w as usize))
        .collect();
    let mut dp = vec![0.0f64; cap as usize + 1];
    for p in pieces {
        for c in (1..=cap as usize).rev() {
            dp[c] = dp[c].max(dp[c - 1] + p);
        }
    }
    dp[cap as usize]
}
fn knapsack_01(items: &[(u32, u32)], cap: u32) -> u64 {
    let mut dp = vec![0u64; cap as usize + 1];
    for &(w, v) in items {
        for c in (w as usize..=cap as usize).rev() {
            dp[c] = dp[c].max(dp[c - w as usize] + v as u64);
        }
    }
    dp[cap as usize]
}
fn greedy_01_by_ratio(items: &[(u32, u32)], cap: u32) -> u64 {
    let mut v = items.to_vec();
    v.sort_by(|a, b| (b.1 as u64 * a.0 as u64).cmp(&(a.1 as u64 * b.0 as u64)));
    let (mut left, mut total) = (cap, 0u64);
    for (w, val) in v {
        if w <= left {
            left -= w;
            total += val as u64;
        }
    }
    total
}
/// 1/2-approximation: best of (ratio-greedy that STOPS at the first item that does not fit) and (the single most valuable item that fits).
fn half_approx(items: &[(u32, u32)], cap: u32) -> u64 {
    let mut v = items.to_vec();
    v.sort_by(|a, b| (b.1 as u64 * a.0 as u64).cmp(&(a.1 as u64 * b.0 as u64)));
    let (mut left, mut prefix) = (cap, 0u64);
    for &(w, val) in &v {
        if w > left {
            break;
        }
        left -= w;
        prefix += val as u64;
    }
    let single = items
        .iter()
        .filter(|&&(w, _)| w <= cap)
        .map(|&(_, v)| v as u64)
        .max()
        .unwrap_or(0);
    prefix.max(single)
}
fn section8_knapsack() {
    let mut r = Rng(0x4A9);
    let mut fails = 0;
    for _ in 0..1000 {
        let n = 1 + r.below(7) as usize;
        let items: Vec<(u32, u32)> = (0..n)
            .map(|_| (r.range(1, 9) as u32, r.range(1, 30) as u32))
            .collect();
        let cap = r.range(1, 25) as u32;
        let (f, o) = (
            fractional_knapsack(&items, cap),
            fractional_oracle(&items, cap),
        );
        assert!((f - o).abs() < 1e-6, "{items:?} cap {cap}: {f} vs {o}");
        let opt = knapsack_01(&items, cap);
        assert!(
            opt as f64 <= f + 1e-9,
            "fractional is a relaxation: an upper bound"
        );
        assert!(greedy_01_by_ratio(&items, cap) <= opt);
        fails += (greedy_01_by_ratio(&items, cap) < opt) as u32;
        assert!(
            2 * half_approx(&items, cap) >= opt,
            "1/2-approximation bound"
        );
    }
    assert!(fails > 0);
    // Hand-made: capacity 50, items (10,60), (20,100), (30,120): ratio greedy takes 160, optimum is 220.
    let items = [(10, 60), (20, 100), (30, 120)];
    assert_eq!(
        (greedy_01_by_ratio(&items, 50), knapsack_01(&items, 50)),
        (160, 220)
    );
    assert!((fractional_knapsack(&items, 50) - 240.0).abs() < 1e-9);
    println!(
        "8. knapsack: fractional greedy == unit-piece DP; ratio greedy lost to the 0/1 DP on {fails}/1000; half-approx bound held"
    );
}

// =====================================================================================================================
// 9. Coin change: greedy (largest coin first) is optimal only for CANONICAL systems. A system is canonical iff greedy is optimal for every amount;
//    a counterexample, if any exists, is below the sum of the two largest coins (Kozen and Zaks), so a DP check up to that bound decides it.
// =====================================================================================================================
fn greedy_coins(coins: &[u32], mut amount: u32) -> u32 {
    let mut n = 0;
    for &c in coins.iter().rev() {
        n += amount / c;
        amount %= c;
    }
    n
}
fn dp_coins(coins: &[u32], upto: u32) -> Vec<u32> {
    let mut dp = vec![u32::MAX; upto as usize + 1];
    dp[0] = 0;
    for a in 1..=upto as usize {
        for &c in coins {
            if c as usize <= a && dp[a - c as usize] != u32::MAX {
                dp[a] = dp[a].min(dp[a - c as usize] + 1);
            }
        }
    }
    dp
}
fn first_counterexample(coins: &[u32], bound: u32) -> Option<u32> {
    let dp = dp_coins(coins, bound);
    (1..=bound).find(|&a| greedy_coins(coins, a) != dp[a as usize])
}
fn is_canonical(coins: &[u32]) -> bool {
    let n = coins.len();
    if n < 3 {
        return n < 2 || coins[0] == 1; // two coins {1, c}: always canonical; without a 1 amounts may be unreachable
    }
    first_counterexample(coins, coins[n - 1] + coins[n - 2]).is_none()
}
fn section9_coins() {
    assert!(is_canonical(&[1, 5, 10, 25]) && is_canonical(&[1, 2, 5, 10, 20, 50, 100, 200]));
    assert_eq!(
        first_counterexample(&[1, 3, 4], 100),
        Some(6),
        "6 = 3 + 3, greedy says 4 + 1 + 1"
    );
    let mut r = Rng(0xC014);
    let (mut non_canon, total) = (0, 3000);
    for _ in 0..total {
        let k = 3 + r.below(3) as usize;
        let mut coins: Vec<u32> = std::iter::once(1)
            .chain((1..k).map(|_| r.range(2, 40) as u32))
            .collect();
        coins.sort();
        coins.dedup();
        if coins.len() < 3 {
            continue;
        }
        let truth = first_counterexample(&coins, 600).is_none(); // far beyond the Kozen-Zaks bound (max coin 40, bound 80)
        assert_eq!(is_canonical(&coins), truth, "{coins:?}");
        non_canon += !truth as u32;
    }
    println!(
        "9. coins: Kozen-Zaks bound check agrees with a 600-amount check on random systems ({non_canon} of ~{total} were non-canonical)"
    );
}

fn main() {
    section7_huffman();
    section8_knapsack();
    section9_coins();
    println!("all Huffman, knapsack and coin sections verified");
}
