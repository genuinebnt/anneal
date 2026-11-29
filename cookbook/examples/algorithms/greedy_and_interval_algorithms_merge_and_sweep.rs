//! RECIPE 5361 (algorithms): merging intervals (closed and half-open), insert and intersect, and sweep lines: the skyline and the union area of rectangles.
//! LEVEL: intermediate
//! Use in: calendars, log and time-range tools, GIS and UI rendering, interview "intervals" tags.   Run: cargo run --release --example greedy_and_interval_algorithms_merge_and_sweep
//! COMMON USES: merging time ranges and log windows, free/busy views, rendering skylines and union-of-rectangles (GIS, UI damage regions).
#![allow(dead_code)]
//!
//! WHAT: section 3 sorts intervals by start and merges each one into the last run when they touch. `touching` picks the convention: true for
//! closed intervals (or half-open ones you want coalesced), false for half-open intervals that stay apart. Mixing the two conventions is the
//! commonest interval bug, so the oracle (union-find over all overlapping pairs) runs on both. Section 6 sweeps a line across the plane: the
//! skyline keeps a max-heap of live heights with lazy deletion, and the union area keeps coverage counts on compressed y coordinates.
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
//! See also: examples/interview/intervals_sweep_questions.rs (the interview-phrased sweep questions).
//! Read: Kleinberg and Tardos, Algorithm Design, chapter 4 (greedy): https://www.cs.princeton.edu/~wayne/kleinberg-tardos/pearson/04GreedyAlgorithms-2x2.pdf
//! Jeff Erickson, Algorithms, chapter 4 (greedy): https://jeffe.cs.illinois.edu/teaching/algorithms/book/04-greedy.pdf
//!
//! TRY NEXT:
//!   - [S] Call `merge_intervals` with the wrong `touching` flag on [1,2) and [2,3), then on [1,2] and [2,3]. Write down which answer is wrong and why.
//!   - [M] Make `merge_intervals` generic over a `Closed`/`HalfOpen` marker type (zero-sized struct implementing a trait with `overlaps`) so the two conventions cannot be mixed by accident; keep the union-find oracle.
//!   - [M] Extend `union_area` to report the perimeter of the union too, and check it against a brute-force grid like the area check.

use std::collections::{BinaryHeap, HashMap, HashSet};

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
/// Closed overlap: [1,2] and [2,3] share the point 2.
fn overlaps_closed(a: Iv, b: Iv) -> bool {
    a.s <= b.e && b.s <= a.e
}
fn rand_ivs(r: &mut Rng, n: usize, max_start: i64, max_len: i64, min_len: i64) -> Vec<Iv> {
    (0..n)
        .map(|_| {
            let s = r.range(0, max_start) as i32;
            iv(s, s + r.range(min_len, max_len) as i32)
        })
        .collect()
}

struct Dsu {
    p: Vec<usize>,
}
impl Dsu {
    fn new(n: usize) -> Self {
        Dsu {
            p: (0..n).collect(),
        }
    }
    fn find(&mut self, x: usize) -> usize {
        if self.p[x] != x {
            let root = self.find(self.p[x]);
            self.p[x] = root; // path compression
        }
        self.p[x]
    }
    fn union(&mut self, a: usize, b: usize) -> bool {
        let (a, b) = (self.find(a), self.find(b));
        if a == b {
            return false;
        }
        self.p[a] = b;
        true
    }
}

// =====================================================================================================================
// 3. Merge, insert, intersect. `touching` selects the convention: true = closed intervals (or half-open you want coalesced),
//    false = half-open and touching intervals stay separate.
// =====================================================================================================================
fn merge_intervals(v: &[Iv], touching: bool) -> Vec<Iv> {
    let mut v = v.to_vec();
    v.sort(); // by start, then end. Never subtract in a comparator (i32 overflow): derive Ord or use sort_by_key.
    let mut out: Vec<Iv> = Vec::new();
    for x in v {
        match out.last_mut() {
            Some(last) if x.s < last.e || (touching && x.s == last.e) => last.e = last.e.max(x.e),
            _ => out.push(x),
        }
    }
    out
}
/// Oracle for merge: connected components of the "overlaps" graph, found with union-find over all O(n^2) pairs.
fn merge_oracle(v: &[Iv], touching: bool) -> Vec<Iv> {
    let mut d = Dsu::new(v.len());
    for i in 0..v.len() {
        for j in i + 1..v.len() {
            if if touching {
                overlaps_closed(v[i], v[j])
            } else {
                overlaps_open(v[i], v[j])
            } {
                d.union(i, j);
            }
        }
    }
    let mut comp: HashMap<usize, Iv> = HashMap::new();
    for (i, &x) in v.iter().enumerate() {
        let root = d.find(i);
        let e = comp.entry(root).or_insert(x);
        e.s = e.s.min(x.s);
        e.e = e.e.max(x.e);
    }
    let mut out: Vec<Iv> = comp.into_values().collect();
    out.sort();
    out
}
/// Insert into a sorted disjoint list (closed, merges touching): copy the left part, absorb overlaps, copy the right part. O(n) and no re-sort.
fn insert_interval(list: &[Iv], new: Iv) -> Vec<Iv> {
    let mut out = Vec::with_capacity(list.len() + 1);
    let mut cur = new;
    let mut i = 0;
    while i < list.len() && list[i].e < cur.s {
        out.push(list[i]);
        i += 1;
    }
    while i < list.len() && list[i].s <= cur.e {
        cur = iv(cur.s.min(list[i].s), cur.e.max(list[i].e));
        i += 1;
    }
    out.push(cur);
    out.extend_from_slice(&list[i..]);
    out
}
/// Intersection of two sorted disjoint CLOSED lists: two pointers, advance the one that ends first.
fn intersect_lists(a: &[Iv], b: &[Iv]) -> Vec<Iv> {
    let (mut i, mut j, mut out) = (0, 0, Vec::new());
    while i < a.len() && j < b.len() {
        let (lo, hi) = (a[i].s.max(b[j].s), a[i].e.min(b[j].e));
        if lo <= hi {
            out.push(iv(lo, hi));
        }
        if a[i].e < b[j].e { i += 1 } else { j += 1 }
    }
    out
}
/// Length of the union of 1-D intervals: sum of merged lengths. Oracle: count covered unit cells.
fn union_length(v: &[Iv]) -> i64 {
    merge_intervals(v, false)
        .iter()
        .map(|x| (x.e - x.s) as i64)
        .sum()
}

fn section3_merge() {
    let mut r = Rng(0x3E46E);
    for _ in 0..1500 {
        let n = r.below(14) as usize;
        let closed = rand_ivs(&mut r, n, 25, 6, 0); // zero-length allowed: closed point intervals
        assert_eq!(merge_intervals(&closed, true), merge_oracle(&closed, true));
        let open = rand_ivs(&mut r, n, 25, 6, 1);
        assert_eq!(merge_intervals(&open, false), merge_oracle(&open, false));
        let cells: HashSet<i32> = open.iter().flat_map(|x| x.s..x.e).collect();
        assert_eq!(union_length(&open), cells.len() as i64);
        // insert: equals re-merging everything.
        let base = merge_intervals(&closed, true);
        let new = rand_ivs(&mut r, 1, 25, 6, 0)[0];
        let mut all = base.clone();
        all.push(new);
        assert_eq!(insert_interval(&base, new), merge_intervals(&all, true));
        // intersection vs all pairs.
        let other = merge_intervals(&rand_ivs(&mut r, n, 25, 6, 0), true);
        let mut brute: Vec<Iv> = base
            .iter()
            .flat_map(|&a| {
                other.iter().filter_map(move |&b| {
                    let (lo, hi) = (a.s.max(b.s), a.e.min(b.e));
                    (lo <= hi).then(|| iv(lo, hi))
                })
            })
            .collect();
        brute.sort();
        assert_eq!(intersect_lists(&base, &other), brute);
    }
    // The convention matters: the same input, two different correct answers.
    let touch = [iv(1, 2), iv(2, 3)];
    assert_eq!(merge_intervals(&touch, true), [iv(1, 3)]);
    assert_eq!(merge_intervals(&touch, false), [iv(1, 2), iv(2, 3)]);
    assert_eq!(merge_intervals(&[], true), []);
    assert_eq!(
        merge_intervals(&[iv(1, 10), iv(2, 3), iv(4, 5)], false),
        [iv(1, 10)],
        "a contained interval must not shrink the end (use max)"
    );
    // The comparator trap: `a.s - b.s` overflows for extreme coordinates; Ord on the struct (or cmp) does not.
    let extreme = [iv(i32::MAX - 1, i32::MAX), iv(i32::MIN, i32::MIN + 1)];
    assert_eq!(
        merge_intervals(&extreme, false),
        [iv(i32::MIN, i32::MIN + 1), iv(i32::MAX - 1, i32::MAX)]
    );
    println!(
        "3. merge/insert/intersect verified against union-find components and all-pairs on 1500 closed and half-open instances"
    );
}

// =====================================================================================================================
// 6. Sweep lines: skyline (max-heap with lazy deletion) and union area of rectangles (compressed-y coverage counts).
// =====================================================================================================================
fn skyline(b: &[(i32, i32, i32)]) -> Vec<(i32, i32)> {
    let mut b = b.to_vec();
    b.sort(); // by left edge
    let mut xs: Vec<i32> = b.iter().flat_map(|&(l, r, _)| [l, r]).collect();
    xs.sort();
    xs.dedup();
    let mut heap: BinaryHeap<(i32, i32)> = BinaryHeap::new(); // (height, right edge)
    let (mut i, mut out, mut last_h) = (0, Vec::new(), 0);
    for x in xs {
        while i < b.len() && b[i].0 <= x {
            heap.push((b[i].2, b[i].1));
            i += 1;
        }
        // Lazy deletion: a building is removed only when it reaches the top and has already ended. Cheaper than a multiset with O(log n) removals.
        while heap.peek().is_some_and(|&(_, right)| right <= x) {
            heap.pop();
        }
        let h = heap.peek().map_or(0, |&(h, _)| h);
        if h != last_h {
            out.push((x, h));
            last_h = h;
        }
    }
    out
}
fn skyline_oracle(b: &[(i32, i32, i32)]) -> Vec<(i32, i32)> {
    let height = |x: i32| {
        b.iter()
            .filter(|&&(l, r, _)| l <= x && x < r)
            .map(|&(_, _, h)| h)
            .max()
            .unwrap_or(0)
    };
    let mut out = Vec::new();
    let mut prev = 0;
    for x in 0..=40 {
        let h = height(x);
        if h != prev {
            out.push((x, h));
            prev = h;
        }
    }
    out
}
fn union_area(rects: &[(i32, i32, i32, i32)]) -> i64 {
    // (x1, y1, x2, y2). Events at x; between consecutive event x's the covered y-length is constant.
    let mut ys: Vec<i32> = rects.iter().flat_map(|&(_, y1, _, y2)| [y1, y2]).collect();
    ys.sort();
    ys.dedup();
    let mut events: Vec<(i32, i32, usize, usize)> = Vec::new(); // (x, +1/-1, y1 idx, y2 idx)
    for &(x1, y1, x2, y2) in rects {
        let (a, b) = (
            ys.binary_search(&y1).unwrap(),
            ys.binary_search(&y2).unwrap(),
        );
        events.push((x1, 1, a, b));
        events.push((x2, -1, a, b));
    }
    events.sort();
    let mut cover = vec![0i32; ys.len()];
    let (mut area, mut prev_x) = (0i64, 0);
    for (x, d, a, b) in events {
        let covered: i64 = (0..ys.len().saturating_sub(1))
            .filter(|&k| cover[k] > 0)
            .map(|k| (ys[k + 1] - ys[k]) as i64)
            .sum();
        area += covered * (x - prev_x) as i64;
        prev_x = x;
        for c in &mut cover[a..b] {
            *c += d;
        }
    }
    area
}
fn section6_sweep() {
    let mut r = Rng(0x5B71);
    for _ in 0..800 {
        let n = r.below(8) as usize;
        let b: Vec<(i32, i32, i32)> = (0..n)
            .map(|_| {
                let l = r.range(0, 30) as i32;
                (l, l + r.range(1, 10) as i32, r.range(1, 15) as i32)
            })
            .collect();
        assert_eq!(skyline(&b), skyline_oracle(&b), "{b:?}");
        let rects: Vec<(i32, i32, i32, i32)> = (0..n)
            .map(|_| {
                let (x, y) = (r.range(0, 12) as i32, r.range(0, 12) as i32);
                (x, y, x + r.range(1, 6) as i32, y + r.range(1, 6) as i32)
            })
            .collect();
        let cells: HashSet<(i32, i32)> = rects
            .iter()
            .flat_map(|&(x1, y1, x2, y2)| (x1..x2).flat_map(move |x| (y1..y2).map(move |y| (x, y))))
            .collect();
        assert_eq!(union_area(&rects), cells.len() as i64);
    }
    assert_eq!(
        skyline(&[
            (2, 9, 10),
            (3, 7, 15),
            (5, 12, 12),
            (15, 20, 10),
            (19, 24, 8)
        ]),
        [
            (2, 10),
            (3, 15),
            (7, 12),
            (12, 0),
            (15, 10),
            (20, 8),
            (24, 0)
        ],
        "the classic LeetCode 218 example"
    );
    println!("6. sweep: skyline and rectangle-union area match brute-force grids on 800 instances");
}

fn main() {
    section3_merge();
    section6_sweep();
    println!("all merge and sweep-line sections verified");
}
