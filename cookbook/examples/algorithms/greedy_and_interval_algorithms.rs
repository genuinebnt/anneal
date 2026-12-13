//! RECIPE 831 (algorithms): greedy algorithms with their proofs and counterexamples: interval scheduling (earliest finish, weighted by DP) and stabbing (minimum arrows).
//! LEVEL: intermediate
//! Use in: schedulers, calendars and booking systems, resource allocation, interview "intervals" and "greedy" tags.   Run: cargo run --release --example greedy_and_interval_algorithms
//! COMMON USES: meeting-room and CPU/job scheduling, picking the most bookings that do not clash, placing the fewest checkpoints, sensors
//! or alarms so that every time window holds one.
#![allow(dead_code)]
//!
//! WHAT: a greedy algorithm makes the locally best choice and never revisits it. That is only correct when you can PROVE it. Two proof templates cover almost everything:
//!   STAYS AHEAD: show by induction that after each step the greedy partial solution is at least as good as any other partial solution (interval scheduling by earliest finish:
//!                after k picks greedy's k-th finish time is <= OPT's k-th finish time, so greedy can fit at least as many).
//!   EXCHANGE:    take any optimal solution and swap its first differing choice for greedy's without making it worse; repeat until it IS greedy's (Huffman, EDF scheduling, Kruskal, fractional knapsack).
//! Every algorithm in the set is checked against a brute-force or DP optimum on hundreds to thousands of seeded random instances, and for each classic trap the plausible-but-wrong greedy is run
//! on the same random instances so the program FINDS a counterexample (and asserts that the correct greedy never loses). Seeing the failure is the point: "greedy works here" is a theorem, not a feeling.
//! Matroid view: when feasible sets form a matroid (forests of a graph, schedulable unit-time jobs), the plain "sort by weight, add if still feasible" greedy is optimal; that is why Kruskal and
//! job sequencing work while 0/1 knapsack (not a matroid) needs DP.
//! Conventions: intervals are HALF-OPEN [s, e) unless a section says closed; [1,2) and [2,3) do not overlap. Mixing the two conventions is the commonest interval bug, section 3 tests both.
//! This file: section 1 (interval scheduling) and section 4 (stabbing). Stabbing is scheduling's twin: the fewest points that hit every closed
//! interval equals the most pairwise-disjoint closed intervals, and both greedies sort by right end.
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
//! Related files: examples/algorithms/bit_tricks.rs is unrelated; see examples/interview/intervals_greedy_bit_questions.rs, intervals_sweep_questions.rs and jump_game_and_greedy_questions.rs for the interview-phrased versions of these problems,
//! examples/algorithms/heuristics_zoo.rs for approximation ratios (set cover appears there too; here it is checked against the exact optimum with the H(d) bound asserted),
//! examples/interview/heaps_streams_scheduling_questions.rs (Q19 meeting rooms II, Q18 task scheduler) for the heap-centred writeups.
//! Read: Kleinberg and Tardos, Algorithm Design, chapter 4 (greedy): https://www.cs.princeton.edu/~wayne/kleinberg-tardos/pearson/04GreedyAlgorithms-2x2.pdf
//! Jeff Erickson, Algorithms, chapter 4 (greedy): https://jeffe.cs.illinois.edu/teaching/algorithms/book/04-greedy.pdf   https://en.wikipedia.org/wiki/Matroid   https://en.wikipedia.org/wiki/Greedy_algorithm
//!
//! TRY NEXT:
//!   - [S] In `earliest_finish`, change the sort key from end time to start time and run section 1: how many of the 1000 random instances lose, and what is the smallest losing instance (print it)?
//!   - [S] In `min_points`, sort by LEFT end instead of right end. Predict whether section 4 still passes, then run it and explain the result with the exchange proof.
//!   - [M] Make `weighted_dp` return the chosen intervals as well as the weight, and check the choice against `weighted_brute` (same weight, pairwise disjoint).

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
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
struct Iv {
    s: i32,
    e: i32,
}
fn iv(s: i32, e: i32) -> Iv {
    Iv { s, e }
}
/// Half-open overlap: [1,2) and [2,3) do NOT overlap.
fn overlaps_open(a: Iv, b: Iv) -> bool {
    a.s < b.e && b.s < a.e
}
fn rand_ivs(r: &mut Rng, n: usize, max_start: i64, max_len: i64, min_len: i64) -> Vec<Iv> {
    (0..n)
        .map(|_| {
            let s = r.range(0, max_start) as i32;
            iv(s, s + r.range(min_len, max_len) as i32)
        })
        .collect()
}

// =====================================================================================================================
// 1. Interval scheduling (activity selection): maximum number of pairwise non-overlapping intervals.
//    PROOF (stays ahead): let greedy pick g1 < g2 < ... and OPT pick o1 < o2 < ...; by induction finish(g_k) <= finish(o_k), because g_k is the earliest-finishing interval
//    compatible with g_{k-1}, and o_k is compatible with o_{k-1}, which finishes no earlier. So greedy never runs out of candidates before OPT does.
//    COUNTEREXAMPLES: earliest START (one long interval blocks many), SHORTEST first (a short one straddles two long compatible ones). Weighted version: greedy by weight fails, DP wins.
// =====================================================================================================================
fn earliest_finish(v: &[Iv]) -> usize {
    let mut v = v.to_vec();
    v.sort_by_key(|x| (x.e, x.s));
    let mut last_end = i32::MIN;
    let mut n = 0;
    for x in v {
        if x.s >= last_end {
            last_end = x.e;
            n += 1;
        }
    }
    n
}
fn earliest_start(v: &[Iv]) -> usize {
    let mut v = v.to_vec();
    v.sort_by_key(|x| (x.s, x.e));
    let mut last_end = i32::MIN;
    let mut n = 0;
    for x in v {
        if x.s >= last_end {
            last_end = x.e;
            n += 1;
        }
    }
    n
}
fn shortest_first(v: &[Iv]) -> usize {
    let mut v = v.to_vec();
    v.sort_by_key(|x| (x.e - x.s, x.s));
    let mut chosen: Vec<Iv> = Vec::new();
    for x in v {
        if chosen.iter().all(|&c| !overlaps_open(c, x)) {
            chosen.push(x);
        }
    }
    chosen.len()
}
/// Brute force over all subsets (n <= 10).
fn max_nonoverlapping_brute(v: &[Iv]) -> usize {
    let n = v.len();
    (0u32..1 << n)
        .filter(|&m| {
            let sel: Vec<Iv> = (0..n).filter(|&i| m >> i & 1 == 1).map(|i| v[i]).collect();
            sel.iter()
                .enumerate()
                .all(|(i, &a)| sel[i + 1..].iter().all(|&b| !overlaps_open(a, b)))
        })
        .map(|m| m.count_ones() as usize)
        .max()
        .unwrap()
}

#[derive(Clone, Copy, Debug)]
struct Wiv {
    s: i32,
    e: i32,
    w: i64,
}
/// Weighted interval scheduling: sort by end; dp[i] = best using the first i intervals; p(i) = how many intervals end at or before s_i (binary search).
fn weighted_dp(v: &[Wiv]) -> i64 {
    let mut v = v.to_vec();
    v.sort_by_key(|x| x.e);
    let ends: Vec<i32> = v.iter().map(|x| x.e).collect();
    let mut dp = vec![0i64; v.len() + 1];
    for (i, x) in v.iter().enumerate() {
        let p = ends.partition_point(|&e| e <= x.s); // intervals 0..p all end by x.s (half-open: touching is fine)
        dp[i + 1] = dp[i].max(x.w + dp[p.min(i)]);
    }
    dp[v.len()]
}
fn weighted_greedy_by_weight(v: &[Wiv]) -> i64 {
    let mut v = v.to_vec();
    v.sort_by_key(|x| Reverse(x.w));
    let mut chosen: Vec<Wiv> = Vec::new();
    for x in v {
        if chosen
            .iter()
            .all(|c| !overlaps_open(iv(c.s, c.e), iv(x.s, x.e)))
        {
            chosen.push(x);
        }
    }
    chosen.iter().map(|c| c.w).sum()
}
fn weighted_brute(v: &[Wiv]) -> i64 {
    let n = v.len();
    (0u32..1 << n)
        .filter_map(|m| {
            let sel: Vec<Wiv> = (0..n).filter(|&i| m >> i & 1 == 1).map(|i| v[i]).collect();
            sel.iter()
                .enumerate()
                .all(|(i, a)| {
                    sel[i + 1..]
                        .iter()
                        .all(|b| !overlaps_open(iv(a.s, a.e), iv(b.s, b.e)))
                })
                .then(|| sel.iter().map(|x| x.w).sum())
        })
        .max()
        .unwrap()
}

fn section1_scheduling() {
    let mut r = Rng(0x5C4ED);
    let (mut lose_start, mut lose_short, mut lose_weight) = (0, 0, 0);
    let mut example_start = None;
    for _ in 0..1500 {
        let n = 1 + r.below(9) as usize;
        let v = rand_ivs(&mut r, n, 14, 7, 1);
        let opt = max_nonoverlapping_brute(&v);
        assert_eq!(earliest_finish(&v), opt, "{v:?}");
        if earliest_start(&v) < opt {
            lose_start += 1;
            example_start.get_or_insert_with(|| v.clone());
        }
        assert!(earliest_start(&v) <= opt && shortest_first(&v) <= opt);
        if shortest_first(&v) < opt {
            lose_short += 1;
        }
    }
    assert!(
        lose_start > 0 && lose_short > 0,
        "both tempting greedies must be shown to fail"
    );
    // Weighted: DP equals brute force; greedy by weight loses on some instances.
    for _ in 0..1000 {
        let n = 1 + r.below(9) as usize;
        let v: Vec<Wiv> = rand_ivs(&mut r, n, 12, 8, 1)
            .into_iter()
            .map(|x| Wiv {
                s: x.s,
                e: x.e,
                w: r.range(1, 20),
            })
            .collect();
        let opt = weighted_brute(&v);
        assert_eq!(weighted_dp(&v), opt);
        assert!(weighted_greedy_by_weight(&v) <= opt);
        if weighted_greedy_by_weight(&v) < opt {
            lose_weight += 1;
        }
    }
    assert!(lose_weight > 0);
    // Hand-made minimal counterexample: the heaviest interval blocks two that sum to more.
    let hand = [
        Wiv { s: 0, e: 10, w: 10 },
        Wiv { s: 0, e: 5, w: 6 },
        Wiv { s: 5, e: 10, w: 6 },
    ];
    assert_eq!(
        (weighted_greedy_by_weight(&hand), weighted_dp(&hand)),
        (10, 12)
    );
    println!(
        "1. scheduling: earliest-finish optimal on 1500 instances; earliest-start lost {lose_start}x, shortest-first {lose_short}x; weight-greedy lost {lose_weight}/1000 to DP; e.g. {:?}",
        example_start.unwrap()
    );
}

// =====================================================================================================================
// 4. Stabbing: minimum points hitting every CLOSED interval (= minimum arrows for balloons).
//    PROOF (exchange): take the interval with the smallest right end e*. Any solution must hit it with some point p <= e*. Moving p to e* still hits everything p hit that
//    OPT needs (each such interval has right end >= e* and left end <= p <= e*), so some optimal solution uses e*. Remove all intervals hit by e*, recurse.
// =====================================================================================================================
fn min_points(v: &[Iv]) -> usize {
    let mut v = v.to_vec();
    v.sort_by_key(|x| x.e);
    let (mut last, mut n) = (None::<i32>, 0);
    for x in v {
        if last.is_none_or(|p| p < x.s) {
            last = Some(x.e);
            n += 1;
        }
    }
    n
}
/// Oracle: coordinates are 0..=12; try every subset of those 13 candidate points.
fn min_points_brute(v: &[Iv]) -> usize {
    (0u32..1 << 13)
        .filter(|&m| {
            v.iter()
                .all(|x| m & ((1u32 << (x.e + 1)) - (1 << x.s)) != 0)
        })
        .map(|m| m.count_ones() as usize)
        .min()
        .unwrap()
}
fn section4_stabbing() {
    let mut r = Rng(0xA880);
    for _ in 0..1500 {
        let n = 1 + r.below(10) as usize;
        let v: Vec<Iv> = (0..n)
            .map(|_| {
                let s = r.range(0, 12) as i32;
                iv(s, (s + r.range(0, 5) as i32).min(12))
            })
            .collect();
        assert_eq!(min_points(&v), min_points_brute(&v), "{v:?}");
    }
    // Balloons that only touch at a point share an arrow (closed), unlike rooms where touching meetings are separate.
    assert_eq!(min_points(&[iv(1, 2), iv(2, 3), iv(3, 4), iv(4, 5)]), 2);
    // Extreme coordinates: sorting by `end` with key (not a subtraction comparator) is safe.
    assert_eq!(
        min_points(&[iv(i32::MIN, i32::MAX), iv(i32::MAX - 1, i32::MAX)]),
        1
    );
    println!("4. stabbing: min arrows equals brute force on 1500 instances");
}

fn main() {
    section1_scheduling();
    section4_stabbing();
    println!("all interval scheduling and stabbing sections verified");
}
