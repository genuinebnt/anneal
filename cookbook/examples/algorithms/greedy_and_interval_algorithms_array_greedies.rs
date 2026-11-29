//! RECIPE 5364 (algorithms): greedy on arrays: gas station, jump game I and II, candy, assign cookies, queue reconstruction, and the smallest subsequence by monotonic stack.
//! LEVEL: intermediate
//! Use in: interview "greedy" and "array" tags, one-pass planning over a route or a list.   Run: cargo run --release --example greedy_and_interval_algorithms_array_greedies
//! COMMON USES: route and fuel planning, fewest hops or refills, fair handouts under neighbour rules, matching requests to the smallest
//! resource that fits, the lexicographically smallest result after deletions (remove k digits).
#![allow(dead_code)]
//!
//! WHAT: section 12 is six one-pass greedies, each next to a slower oracle: DP for the jumps, brute force for the cookies and the starts of the
//! gas station, a fixpoint loop for the candy. Section 13 keeps a monotonic stack: pop while the top is larger than the incoming element AND
//! enough elements remain to still reach length m. Exchange: a smaller earlier element always beats a larger one.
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
//! See also: examples/interview/jump_game_and_greedy_questions.rs (the interview-phrased versions of these problems).
//! Read: Kleinberg and Tardos, Algorithm Design, chapter 4 (greedy): https://www.cs.princeton.edu/~wayne/kleinberg-tardos/pearson/04GreedyAlgorithms-2x2.pdf
//! Jeff Erickson, Algorithms, chapter 4 (greedy): https://jeffe.cs.illinois.edu/teaching/algorithms/book/04-greedy.pdf
//!
//! TRY NEXT:
//!   - [S] In `gas_station`, restart at i instead of i + 1 when the tank goes negative. Which oracle catches it, and on what input?
//!   - [S] Solve candy with ONE left-to-right pass only. Let `candy_fixpoint` find the smallest input where it gives too few.
//!   - [M] Write `min_jumps` as a BFS over levels and keep all three versions agreeing on the 1500 instances.

use std::cmp::Reverse;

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
    fn shuffle<T>(&mut self, v: &mut [T]) {
        for i in (1..v.len()).rev() {
            v.swap(i, self.below(i as u64 + 1) as usize);
        }
    }
}

// =====================================================================================================================
// 12. Array greedies: gas station, jump game I/II, candy, assign cookies, queue reconstruction by height.
// =====================================================================================================================
/// If total gas >= total cost a start exists; whenever the tank goes negative at i, no start in (last_start..=i) works (each had a non-negative prefix when it reached i), so restart at i + 1.
fn gas_station(gas: &[i32], cost: &[i32]) -> Option<usize> {
    let (mut total, mut tank, mut start) = (0i64, 0i64, 0);
    for i in 0..gas.len() {
        let d = (gas[i] - cost[i]) as i64;
        total += d;
        tank += d;
        if tank < 0 {
            start = i + 1;
            tank = 0;
        }
    }
    (total >= 0 && start < gas.len()).then_some(start)
}
fn gas_valid_starts(gas: &[i32], cost: &[i32]) -> Vec<usize> {
    let n = gas.len();
    (0..n)
        .filter(|&s| {
            let mut tank = 0i64;
            (0..n).all(|k| {
                let i = (s + k) % n;
                tank += (gas[i] - cost[i]) as i64;
                tank >= 0
            })
        })
        .collect()
}
fn can_jump(a: &[usize]) -> bool {
    let mut far = 0;
    for (i, &x) in a.iter().enumerate() {
        if i > far {
            return false;
        }
        far = far.max(i + x);
    }
    true
}
fn can_jump_dp(a: &[usize]) -> bool {
    let mut ok = vec![false; a.len()];
    ok[0] = true;
    for i in 0..a.len() {
        if ok[i] {
            ok[i + 1..(i + a[i] + 1).min(a.len())].fill(true);
        }
    }
    ok[a.len() - 1]
}
/// Jump game II as implicit BFS: `end` is the reach of the current number of jumps, `far` the reach of one more.
fn min_jumps(a: &[usize]) -> Option<usize> {
    let (mut jumps, mut end, mut far) = (0, 0, 0);
    for i in 0..a.len() - 1 {
        far = far.max(i + a[i]);
        if i == end {
            if far == i {
                return None;
            }
            jumps += 1;
            end = far;
            if end >= a.len() - 1 {
                break;
            }
        }
    }
    Some(jumps)
}
fn min_jumps_dp(a: &[usize]) -> Option<usize> {
    let n = a.len();
    let mut dp = vec![usize::MAX; n];
    dp[0] = 0;
    for i in 0..n {
        if dp[i] == usize::MAX {
            continue;
        }
        for j in i + 1..(i + a[i] + 1).min(n) {
            dp[j] = dp[j].min(dp[i] + 1);
        }
    }
    (dp[n - 1] != usize::MAX).then_some(dp[n - 1])
}
/// Candy: left-to-right pass enforces "higher than left neighbour", right-to-left enforces the right one; take the max. Each pass is a one-sided greedy.
fn candy(rating: &[i32]) -> i64 {
    let n = rating.len();
    let mut c = vec![1i64; n];
    for i in 1..n {
        if rating[i] > rating[i - 1] {
            c[i] = c[i - 1] + 1;
        }
    }
    for i in (0..n.saturating_sub(1)).rev() {
        if rating[i] > rating[i + 1] {
            c[i] = c[i].max(c[i + 1] + 1);
        }
    }
    c.iter().sum()
}
/// Oracle: start with 1 each and keep raising violators until stable; the fixpoint is the pointwise-minimal valid assignment.
fn candy_fixpoint(rating: &[i32]) -> i64 {
    let n = rating.len();
    let mut c = vec![1i64; n];
    loop {
        let mut changed = false;
        for i in 0..n {
            for j in [i.wrapping_sub(1), i + 1] {
                if j < n && rating[i] > rating[j] && c[i] <= c[j] {
                    c[i] = c[j] + 1;
                    changed = true;
                }
            }
        }
        if !changed {
            return c.iter().sum();
        }
    }
}
fn assign_cookies(greed: &[u32], size: &[u32]) -> usize {
    let (mut g, mut s) = (greed.to_vec(), size.to_vec());
    g.sort();
    s.sort();
    let (mut i, mut j) = (0, 0);
    while i < g.len() && j < s.len() {
        if s[j] >= g[i] {
            i += 1; // smallest cookie that satisfies the least greedy child: using a bigger one could only waste it
        }
        j += 1;
    }
    i
}
fn cookies_brute(greed: &[u32], size: &[u32], i: usize, used: u32) -> usize {
    if i == greed.len() {
        return 0;
    }
    let mut best = cookies_brute(greed, size, i + 1, used); // child i gets nothing
    for j in 0..size.len() {
        if used >> j & 1 == 0 && size[j] >= greed[i] {
            best = best.max(1 + cookies_brute(greed, size, i + 1, used | 1 << j));
        }
    }
    best
}
/// People (height, k): k = number of people in front who are at least as tall. Place the tallest first (they are unaffected by shorter people), each at index k.
fn reconstruct_queue(mut p: Vec<(u32, usize)>) -> Vec<(u32, usize)> {
    p.sort_by_key(|&(h, k)| (Reverse(h), k));
    let mut q = Vec::with_capacity(p.len());
    for x in p {
        q.insert(x.1, x);
    }
    q
}
fn section12_arrays() {
    let mut r = Rng(0xA44A);
    for _ in 0..1500 {
        let n = 1 + r.below(7) as usize;
        let gas: Vec<i32> = (0..n).map(|_| r.range(0, 6) as i32).collect();
        let cost: Vec<i32> = (0..n).map(|_| r.range(0, 6) as i32).collect();
        let valid = gas_valid_starts(&gas, &cost);
        match gas_station(&gas, &cost) {
            Some(s) => assert!(valid.contains(&s), "{gas:?} {cost:?}"),
            None => assert!(valid.is_empty(), "{gas:?} {cost:?} {valid:?}"),
        }
        let a: Vec<usize> = (0..n + 1).map(|_| r.below(4) as usize).collect();
        assert_eq!(can_jump(&a), can_jump_dp(&a), "{a:?}");
        assert_eq!(min_jumps(&a), min_jumps_dp(&a), "{a:?}");
        let ratings: Vec<i32> = (0..n + 2).map(|_| r.range(0, 5) as i32).collect();
        assert_eq!(candy(&ratings), candy_fixpoint(&ratings), "{ratings:?}");
        let g: Vec<u32> = (0..r.below(6)).map(|_| r.range(1, 6) as u32).collect();
        let s: Vec<u32> = (0..r.below(6)).map(|_| r.range(1, 6) as u32).collect();
        assert_eq!(
            assign_cookies(&g, &s),
            cookies_brute(&g, &s, 0, 0),
            "{g:?} {s:?}"
        );
        // Queue: build a true queue, derive k's, shuffle, reconstruct, check every constraint.
        let heights: Vec<u32> = (0..n + 3).map(|_| r.range(1, 5) as u32).collect();
        let people: Vec<(u32, usize)> = heights
            .iter()
            .enumerate()
            .map(|(i, &h)| (h, heights[..i].iter().filter(|&&x| x >= h).count()))
            .collect();
        let mut shuffled = people.clone();
        r.shuffle(&mut shuffled);
        let q = reconstruct_queue(shuffled.clone());
        for (i, &(h, k)) in q.iter().enumerate() {
            assert_eq!(q[..i].iter().filter(|&&(x, _)| x >= h).count(), k);
        }
        let (mut a1, mut a2) = (q.clone(), shuffled);
        a1.sort();
        a2.sort();
        assert_eq!(a1, a2, "same people");
    }
    assert_eq!(gas_station(&[1, 2, 3, 4, 5], &[3, 4, 5, 1, 2]), Some(3));
    assert_eq!(gas_station(&[2, 3, 4], &[3, 4, 3]), None);
    assert_eq!(candy(&[1, 0, 2]), 5);
    println!(
        "12. gas station, jump I/II, candy, cookies, queue reconstruction agree with DP/brute-force/fixpoint oracles on 1500 instances"
    );
}

// =====================================================================================================================
// 13. Smallest subsequence of length m with a monotonic stack (also "remove k digits"). Pop while the top is larger than the incoming
//     element AND enough elements remain to still reach length m. EXCHANGE: a smaller earlier element always beats a larger one.
// =====================================================================================================================
fn smallest_subsequence(s: &[u8], m: usize) -> Vec<u8> {
    let mut st: Vec<u8> = Vec::with_capacity(m);
    let n = s.len();
    for (i, &c) in s.iter().enumerate() {
        while st.last().is_some_and(|&t| t > c) && st.len() - 1 + (n - i) >= m {
            st.pop();
        }
        if st.len() < m {
            st.push(c);
        }
    }
    st
}
fn remove_k_digits(num: &str, k: usize) -> String {
    let kept = smallest_subsequence(num.as_bytes(), num.len().saturating_sub(k));
    let s: String = kept.iter().map(|&b| b as char).collect();
    let t = s.trim_start_matches('0');
    if t.is_empty() {
        "0".to_string()
    } else {
        t.to_string()
    }
}
fn smallest_subseq_brute(s: &[u8], m: usize) -> Vec<u8> {
    let n = s.len();
    (0u32..1 << n)
        .filter(|x| x.count_ones() as usize == m)
        .map(|x| {
            (0..n)
                .filter(|&i| x >> i & 1 == 1)
                .map(|i| s[i])
                .collect::<Vec<u8>>()
        })
        .min()
        .unwrap()
}
fn section13_monotonic() {
    let mut r = Rng(0x5E0);
    for _ in 0..1000 {
        let n = 1 + r.below(10) as usize;
        let s: Vec<u8> = (0..n).map(|_| b'0' + r.below(4) as u8).collect();
        let m = r.below(n as u64 + 1) as usize;
        assert_eq!(
            smallest_subsequence(&s, m),
            smallest_subseq_brute(&s, m),
            "{:?} {m}",
            String::from_utf8_lossy(&s)
        );
        let k = n - m;
        let digits = String::from_utf8(s.clone()).unwrap();
        let brute: u64 = smallest_subseq_brute(&s, m)
            .iter()
            .fold(0, |a, &b| a * 10 + (b - b'0') as u64);
        assert_eq!(remove_k_digits(&digits, k).parse::<u64>().unwrap(), brute);
    }
    assert_eq!(remove_k_digits("1432219", 3), "1219");
    assert_eq!(remove_k_digits("10200", 1), "200", "leading zeros stripped");
    assert_eq!(
        remove_k_digits("10", 2),
        "0",
        "removing everything yields 0"
    );
    println!(
        "13. monotonic stack: smallest subsequence / remove-k-digits equal the subset brute force on 1000 strings"
    );
}

fn main() {
    section12_arrays();
    section13_monotonic();
    println!("all array-greedy and monotonic-stack sections verified");
}
