//! RECIPE 4756 (interview): greedy interview questions in Rust: jump game I and II, gas station, task scheduler, partition labels, candy, each checked against a brute-force oracle.
//! LEVEL: intermediate
//! Use in: coding interviews (LeetCode "greedy" tag), schedulers and cooldown queues, one-pass planning over an array.   Run: cargo run --release --example jump_game_and_greedy_questions
//! COMMON USES: reachability in one pass, cooldown scheduling, splitting by last occurrence, two-pass constraints (left then right).
#![allow(dead_code)]
//! Read: https://www.techinterviewhandbook.org/grind75 (confirmed reachable, HTTP 200) , https://neetcode.io/practice (HTTP 200) , https://graphics.stanford.edu/~seander/bithacks.html ,
//! https://doc.rust-lang.org/std/primitive.u32.html , https://doc.rust-lang.org/std/primitive.slice.html#method.sort_by_key
//! FREQUENCY TAGS ARE EDITORIAL JUDGMENT: the LeetCode problem-list pages answered HTTP 403 to curl, so per-company counts could not be confirmed. The question SELECTION follows the
//! interval/greedy/bit sections of the Grind 75 and NeetCode lists linked above (pages reachable; the exact membership of each problem was not machine-checked), and `[asked: ...]` is my own estimate.
//! See also: examples/algorithms/greedy_and_interval_algorithms_array_greedies.rs (exchange arguments and counterexamples for greedy choices),
//! examples/interview/heaps_streams_scheduling_questions.rs (Q18 task scheduler with a heap).
//! Part 3 of 5 of the interval, greedy and bit questions. Before: intervals_sweep_questions.rs (Q6-Q9). Next: key_bit_tricks_questions.rs (Q15-Q22).
//!
//! QUESTION BANK
//! Q10. Jump game I and II (LC 55, 45): can you reach the end, and in how few jumps? [Medium] [asked: very common]
//! Q11. Gas station (LC 134): which starting station completes the circuit? [Medium] [asked: common]
//! Q12. Task scheduler (LC 621): the least time to run all tasks with a cooldown between equal tasks. [Medium] [asked: very common]
//! Q13. Partition labels (LC 763): split a string into as many parts as possible so each letter appears in only one part. [Medium] [asked: common]
//! Q14. Candy (LC 135): distribute minimum candies so higher-rated neighbours get more. [Hard] [asked: common]

use std::collections::{HashMap, HashSet};

// ---------------------------------------------------------------------------------------------------------------------
// Plumbing: seeded xorshift and helpers.
// ---------------------------------------------------------------------------------------------------------------------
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
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
    fn int(&mut self, lo: i32, hi: i32) -> i32 {
        lo + (self.next() % (hi - lo + 1) as u64) as i32
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// Q10. Jump game I / II. Interviewer: "nums[i] is the max jump length from i. (I) Can you reach the last index? (II) Minimum jumps?" Approach I: track the farthest reachable index; if i > far you are
// stuck. O(n), O(1). Approach II: implicit BFS: `end` = reach of the current jump count, `far` = reach with one more jump; crossing `end` costs a jump. O(n). A DP is O(n^2) (the oracle here).
// Rust wrinkle: indices are `usize`, so `far = far.max(i + x)` is fine but `i - 1` on i = 0 panics in debug; keep everything additive. Edge: a single-element array needs 0 jumps (loop to len-1).
// Follow-ups: jump game III (BFS), IV (BFS on equal values), V (DP with memo), return the path.
// ---------------------------------------------------------------------------------------------------------------------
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
fn jump(a: &[usize]) -> usize {
    let (mut jumps, mut end, mut far) = (0, 0, 0);
    for (i, &x) in a.iter().enumerate().take(a.len().saturating_sub(1)) {
        far = far.max(i + x);
        if i == end {
            jumps += 1;
            end = far;
        }
    }
    jumps
}
fn jump_dp(a: &[usize]) -> Option<usize> {
    let n = a.len();
    let mut dp = vec![usize::MAX; n];
    dp[0] = 0;
    for i in 0..n {
        if dp[i] < usize::MAX {
            for j in i + 1..=(i + a[i]).min(n - 1) {
                dp[j] = dp[j].min(dp[i] + 1);
            }
        }
    }
    (dp[n - 1] != usize::MAX).then_some(dp[n - 1])
}
fn q10() {
    assert!(can_jump(&[2, 3, 1, 1, 4]) && !can_jump(&[3, 2, 1, 0, 4]) && can_jump(&[0]));
    assert_eq!(jump(&[2, 3, 1, 1, 4]), 2);
    assert_eq!(jump(&[1]), 0);
    let mut r = Rng(0x600A);
    for _ in 0..3000 {
        let n = 1 + r.below(9);
        let a: Vec<usize> = (0..n).map(|_| r.below(4)).collect();
        assert_eq!(can_jump(&a), jump_dp(&a).is_some(), "{a:?}");
        if let Some(d) = jump_dp(&a) {
            assert_eq!(jump(&a), d, "{a:?}"); // `jump` assumes reachability, as the problem guarantees
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// Q11. Gas station. Interviewer: "gas[i] is gained at station i, cost[i] to reach i+1 on a circle. Return the starting index that completes the lap, or -1." Approach: if total gas < total cost
// there is no answer. Otherwise scan once keeping the tank; when it drops below 0 at i, no start in (start..=i) works, so restart at i+1. PROOF: every skipped start had a non-negative tank on
// reaching i (that is how it got past earlier stations), so starting later only has LESS fuel; hence the failure at i kills them all. O(n), O(1).
// Rust wrinkle: sum in i64 (i32 differences can overflow when summed); return `Option<usize>` instead of -1. Follow-ups: all valid starts (prefix minima), multiple laps.
// ---------------------------------------------------------------------------------------------------------------------
fn can_complete_circuit(gas: &[i32], cost: &[i32]) -> Option<usize> {
    let (mut total, mut tank, mut start) = (0i64, 0i64, 0);
    for i in 0..gas.len() {
        let d = gas[i] as i64 - cost[i] as i64;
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
            let mut t = 0i64;
            (0..n).all(|k| {
                let i = (s + k) % n;
                t += gas[i] as i64 - cost[i] as i64;
                t >= 0
            })
        })
        .collect()
}
fn q11() {
    assert_eq!(
        can_complete_circuit(&[1, 2, 3, 4, 5], &[3, 4, 5, 1, 2]),
        Some(3)
    );
    assert_eq!(can_complete_circuit(&[2, 3, 4], &[3, 4, 3]), None);
    let mut r = Rng(0x600B);
    for _ in 0..3000 {
        let n = 1 + r.below(7);
        let gas: Vec<i32> = (0..n).map(|_| r.int(0, 6)).collect();
        let cost: Vec<i32> = (0..n).map(|_| r.int(0, 6)).collect();
        let valid = gas_valid_starts(&gas, &cost);
        match can_complete_circuit(&gas, &cost) {
            Some(s) => assert!(valid.contains(&s)),
            None => assert!(valid.is_empty()),
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// Q12. Task scheduler. Interviewer: "Tasks A-Z, one per time unit; two equal tasks must be at least n units apart (idle allowed). Minimum total time?" Approach (closed form): let f = the max
// frequency and k = how many tasks have frequency f. The frame (f-1)*(n+1) + k is forced; other tasks fill the idle slots; if there are more tasks than the frame has slots, no idling is
// needed, so the answer is max(len, frame). Alternative: simulate with a max-heap and a cooldown queue (see heaps_streams_scheduling_questions.rs Q18). O(len) time, O(26) space.
// Rust wrinkle: count with `[u32; 26]` indexed by `b - b'A'`; `saturating_sub(1)` guards an empty input. Follow-up: output the actual schedule; rearrange a string so no two equal are adjacent.
// ---------------------------------------------------------------------------------------------------------------------
fn least_interval(tasks: &str, n: u32) -> u32 {
    let mut cnt = [0u32; 26];
    for b in tasks.bytes() {
        cnt[(b - b'A') as usize] += 1;
    }
    let f = *cnt.iter().max().unwrap();
    let k = cnt.iter().filter(|&&c| c == f).count() as u32;
    (tasks.len() as u32).max(f.saturating_sub(1) * (n + 1) + k)
}
fn least_interval_bfs(tasks: &str, n: u32) -> u32 {
    let mut counts = [0u32; 26];
    tasks.bytes().for_each(|b| counts[(b - b'A') as usize] += 1);
    let kinds: Vec<u32> = counts.iter().copied().filter(|&c| c > 0).collect();
    let k = kinds.len();
    let mut layer: HashSet<(Vec<u32>, Vec<u32>)> = HashSet::from([(kinds, vec![0; k])]);
    let mut steps = 0;
    loop {
        if layer.iter().any(|(rem, _)| rem.iter().all(|&c| c == 0)) {
            return steps;
        }
        let mut next = HashSet::new();
        for (rem, cd) in &layer {
            let tick: Vec<u32> = cd.iter().map(|&c| c.saturating_sub(1)).collect();
            next.insert((rem.clone(), tick.clone()));
            for i in 0..k {
                if rem[i] > 0 && cd[i] == 0 {
                    let (mut r2, mut c2) = (rem.clone(), tick.clone());
                    r2[i] -= 1;
                    c2[i] = n;
                    next.insert((r2, c2));
                }
            }
        }
        layer = next;
        steps += 1;
    }
}
fn q12() {
    assert_eq!(least_interval("AAABBB", 2), 8);
    assert_eq!(least_interval("AAABBB", 0), 6);
    assert_eq!(least_interval("AAAAAABCDEFG", 2), 16);
    let mut r = Rng(0x600C);
    for _ in 0..400 {
        let len = 1 + r.below(7);
        let s: String = (0..len)
            .map(|_| (b'A' + r.below(3) as u8) as char)
            .collect();
        let n = r.below(4) as u32;
        assert_eq!(
            least_interval(&s, n),
            least_interval_bfs(&s, n),
            "{s} n={n}"
        );
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// Q13. Partition labels. Interviewer: "Split s into as many parts as possible so that each letter appears in at most one part; return the sizes." Approach: record each letter's LAST index;
// sweep, extending the current part's end to max(last[c]); when i reaches the end, close the part. Greedy: closing as early as forced yields the most parts. O(n), O(26).
// Rust wrinkle: `[usize; 26]` of last positions via `enumerate` (later writes win); bytes not chars since the alphabet is lowercase ASCII. Follow-ups: Unicode (HashMap), minimum parts, merge intervals view.
// ---------------------------------------------------------------------------------------------------------------------
fn partition_labels(s: &str) -> Vec<usize> {
    let b = s.as_bytes();
    let mut last = [0usize; 26];
    for (i, &c) in b.iter().enumerate() {
        last[(c - b'a') as usize] = i;
    }
    let (mut out, mut start, mut end) = (Vec::new(), 0, 0);
    for (i, &c) in b.iter().enumerate() {
        end = end.max(last[(c - b'a') as usize]);
        if i == end {
            out.push(end - start + 1);
            start = i + 1;
        }
    }
    out
}
fn partition_brute(s: &str) -> usize {
    let b = s.as_bytes();
    let n = b.len();
    (0u32..1 << (n - 1))
        .filter(|&cuts| {
            let mut part_of = HashMap::new();
            let mut part = 0;
            b.iter().enumerate().all(|(i, &c)| {
                if i > 0 && cuts >> (i - 1) & 1 == 1 {
                    part += 1;
                }
                *part_of.entry(c).or_insert(part) == part
            })
        })
        .map(|c| c.count_ones() as usize + 1)
        .max()
        .unwrap()
}
fn q13() {
    assert_eq!(partition_labels("ababcbacadefegdehijhklij"), [9, 7, 8]);
    assert_eq!(partition_labels("eccbbbbdec"), [10]);
    let mut r = Rng(0x600D);
    for _ in 0..1500 {
        let n = 1 + r.below(11);
        let s: String = (0..n).map(|_| (b'a' + r.below(5) as u8) as char).collect();
        let parts = partition_labels(&s);
        assert_eq!(parts.iter().sum::<usize>(), n);
        assert_eq!(parts.len(), partition_brute(&s), "{s}");
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// Q14. Candy. Interviewer: "Each child has a rating; everyone gets at least one candy; a child with a higher rating than a neighbour gets more than that neighbour. Minimum total?" Approach:
// two one-sided greedy passes: left-to-right enforces "more than the left neighbour", right-to-left enforces the right one with `max`; sum. O(n), O(n). (O(1) space version counts slope runs.)
// Rust wrinkle: `for i in (0..n-1).rev()` underflows for n = 0 (`n - 1`): use `saturating_sub`. Sum in i64/usize. Equal ratings impose NO constraint (a common bug: `>=`).
// Oracle: raise violators to a fixpoint (the least valid assignment). Follow-ups: circular children, ratings with ties, the O(1) space version.
// ---------------------------------------------------------------------------------------------------------------------
fn candy(r: &[i32]) -> usize {
    let n = r.len();
    let mut c = vec![1usize; n];
    for i in 1..n {
        if r[i] > r[i - 1] {
            c[i] = c[i - 1] + 1;
        }
    }
    for i in (0..n.saturating_sub(1)).rev() {
        if r[i] > r[i + 1] {
            c[i] = c[i].max(c[i + 1] + 1);
        }
    }
    c.iter().sum()
}
fn candy_fixpoint(r: &[i32]) -> usize {
    let n = r.len();
    let mut c = vec![1usize; n];
    loop {
        let mut changed = false;
        for i in 0..n {
            for j in [i.wrapping_sub(1), i + 1] {
                if j < n && r[i] > r[j] && c[i] <= c[j] {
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
fn q14() {
    assert_eq!(candy(&[1, 0, 2]), 5);
    assert_eq!(candy(&[1, 2, 2]), 4);
    assert_eq!(candy(&[]), 0);
    let mut r = Rng(0x600E);
    for _ in 0..3000 {
        let v: Vec<i32> = (0..r.below(10)).map(|_| r.int(0, 5)).collect();
        assert_eq!(candy(&v), candy_fixpoint(&v), "{v:?}");
    }
}

fn main() {
    q10();
    println!("Q10: ok");
    q11();
    println!("Q11: ok");
    q12();
    println!("Q12: ok");
    q13();
    println!("Q13: ok");
    q14();
    println!("Q14: ok");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn leetcode_examples() {
        assert!(can_jump(&[2, 3, 1, 1, 4]) && !can_jump(&[3, 2, 1, 0, 4]));
        assert_eq!(jump(&[2, 3, 1, 1, 4]), 2);
        assert_eq!(
            can_complete_circuit(&[1, 2, 3, 4, 5], &[3, 4, 5, 1, 2]),
            Some(3)
        );
        assert_eq!(least_interval("AAABBB", 2), 8);
        assert_eq!(partition_labels("ababcbacadefegdehijhklij"), [9, 7, 8]);
        assert_eq!((candy(&[1, 0, 2]), candy(&[1, 2, 2])), (5, 4));
    }
}
