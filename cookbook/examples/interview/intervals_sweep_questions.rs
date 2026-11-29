//! RECIPE 4755 (interview): interval interview questions in Rust solved with a sweep: employee free time, My Calendar I/II/III, car pooling, interval list intersections.
//! LEVEL: intermediate
//! Use in: coding interviews (LeetCode "intervals" tag), calendar and scheduling code, merging time windows.   Run: cargo run --release --example intervals_sweep_questions
//! COMMON USES: finding common free time, booking with no double or triple booking, capacity checks with a difference map, intersecting schedules.
#![allow(dead_code)]
//! Read: https://www.techinterviewhandbook.org/grind75 (confirmed reachable, HTTP 200) , https://neetcode.io/practice (HTTP 200) , https://graphics.stanford.edu/~seander/bithacks.html ,
//! https://doc.rust-lang.org/std/primitive.u32.html , https://doc.rust-lang.org/std/primitive.slice.html#method.sort_by_key
//! FREQUENCY TAGS ARE EDITORIAL JUDGMENT: the LeetCode problem-list pages answered HTTP 403 to curl, so per-company counts could not be confirmed. The question SELECTION follows the
//! interval/greedy/bit sections of the Grind 75 and NeetCode lists linked above (pages reachable; the exact membership of each problem was not machine-checked), and `[asked: ...]` is my own estimate.
//! See also: examples/algorithms/greedy_and_interval_algorithms_merge_and_sweep.rs and greedy_and_interval_algorithms_rooms_and_calendars.rs (the proofs and counterexamples behind these),
//! examples/interview/heaps_streams_scheduling_questions.rs (Q18/Q19 task scheduler and meeting rooms with heaps).
//! Part 2 of 5 of the interval, greedy and bit questions. Before: intervals_greedy_bit_questions.rs (Q1-Q5). Next: jump_game_and_greedy_questions.rs (Q10-Q14).
//!
//! TRY NEXT:
//!   - [M] Extend `q7`'s `Booker` into a K-booking calendar that returns WHICH existing booking blocks a rejected request; keep the naive-list oracle and add a test with 10,000 random operations.
//!
//! QUESTION BANK
//! Q6. Employee free time (LC 759): the common free intervals of several employees' schedules. [Hard] [asked: common]
//! Q7. My Calendar I, II, III (LC 729, 731, 732): booking with no double, no triple, and k-booking queries. [Medium] [asked: common]
//! Q8. Car pooling (LC 1094): can all trips be served without exceeding the capacity? [Medium] [asked: common]
//! Q9. Interval list intersections (LC 986): intersect two sorted lists of disjoint intervals. [Medium] [asked: common]

use std::collections::BTreeMap;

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
type Iv = (i32, i32);
fn rand_ivs(r: &mut Rng, n: usize, max_start: i32, max_len: i32, min_len: i32) -> Vec<Iv> {
    (0..n)
        .map(|_| {
            let s = r.int(0, max_start);
            (s, s + r.int(min_len, max_len))
        })
        .collect()
}
/// Oracle shared by several questions: the most intervals alive at one integer point (half-open).
fn depth_brute(v: &[Iv]) -> usize {
    v.iter()
        .map(|p| v.iter().filter(|x| x.0 <= p.0 && p.0 < x.1).count())
        .max()
        .unwrap_or(0)
}

// ---------------------------------------------------------------------------------------------------------------------
// Borrowed from Q1 (intervals_greedy_bit_questions.rs), where it is explained: `merge`.
// ---------------------------------------------------------------------------------------------------------------------
fn merge(mut v: Vec<Iv>) -> Vec<Iv> {
    v.sort_by_key(|x| x.0);
    let mut out: Vec<Iv> = Vec::with_capacity(v.len());
    for x in v {
        match out.last_mut() {
            Some(last) if x.0 <= last.1 => last.1 = last.1.max(x.1),
            _ => out.push(x),
        }
    }
    out
}

// ---------------------------------------------------------------------------------------------------------------------
// Q6. Employee free time. Interviewer: "Each employee has a sorted list of busy intervals. Return the finite intervals when EVERYONE is free." Approach: flatten all busy intervals, sort by
// start, merge; the gaps between consecutive merged intervals are the answer (half-open: a gap exists only if next.start > cur.end). O(N log N), N = total intervals.
// Better for k sorted lists: k-way merge with a heap, O(N log k). Rust wrinkle: `flatten().copied().collect()` over `Vec<Vec<Iv>>`; `windows(2)` over the merged list yields the gaps directly.
// Mistakes: reporting the infinite regions before the first or after the last meeting; treating a zero-length gap as free. Follow-ups: heap version, the longest common free slot of length >= d.
// ---------------------------------------------------------------------------------------------------------------------
fn employee_free_time(schedules: &[Vec<Iv>]) -> Vec<Iv> {
    let all: Vec<Iv> = schedules.iter().flatten().copied().collect();
    let mut merged = {
        let mut v = all;
        v.sort_by_key(|x| x.0);
        let mut out: Vec<Iv> = Vec::new();
        for x in v {
            match out.last_mut() {
                Some(l) if x.0 <= l.1 => l.1 = l.1.max(x.1), // touching busy blocks leave no free time, so merge them too
                _ => out.push(x),
            }
        }
        out
    };
    merged.shrink_to_fit();
    merged.windows(2).map(|w| (w[0].1, w[1].0)).collect()
}
fn free_time_oracle(schedules: &[Vec<Iv>]) -> Vec<Iv> {
    // Unit cells 0..60 that are busy for someone; free runs strictly between the first and last busy cell.
    let busy: Vec<bool> = (0..60)
        .map(|t| schedules.iter().flatten().any(|&(s, e)| s <= t && t < e))
        .collect();
    let (first, last) = match (busy.iter().position(|&b| b), busy.iter().rposition(|&b| b)) {
        (Some(a), Some(b)) => (a, b),
        _ => return vec![],
    };
    let mut out = Vec::new();
    let mut t = first;
    while t <= last {
        if busy[t] {
            t += 1;
            continue;
        }
        let start = t;
        while !busy[t] {
            t += 1;
        }
        out.push((start as i32, t as i32));
    }
    out
}
fn q6() {
    let s = vec![vec![(1, 2), (5, 6)], vec![(1, 3)], vec![(4, 10)]];
    assert_eq!(employee_free_time(&s), [(3, 4)]);
    let mut r = Rng(0x6006);
    for _ in 0..1500 {
        let people = 1 + r.below(4);
        let sch: Vec<Vec<Iv>> = (0..people)
            .map(|_| {
                let n = r.below(5);
                merge(rand_ivs(&mut r, n, 40, 6, 1))
            })
            .collect();
        assert_eq!(employee_free_time(&sch), free_time_oracle(&sch), "{sch:?}");
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// Q7. My Calendar I / II / III. Interviewer: "book(start, end) returns true if it causes no double booking (I) / no triple booking (II); III returns the max k-booking after each call."
// Approach: a BTreeMap of +1/-1 deltas per time point; booking adds two deltas, walking the map in key order yields the running overlap. I = limit 1, II = limit 2, III = no limit (return the
// max). One struct covers all three; reject by rolling the two deltas back. O(n) per booking with a plain map walk; a segment tree or balanced tree with lazy counts gives O(log n).
// Rust wrinkle: `entry(k).or_default()` for counters; remove keys that fall to 0 on rollback (otherwise the map grows with phantom points). Half-open [s, e): touching bookings are fine.
// Follow-ups: cancel a booking, "find the first free slot of length L", sharded calendars per room.
// ---------------------------------------------------------------------------------------------------------------------
#[derive(Default)]
struct Booker {
    delta: BTreeMap<i32, i32>,
}
impl Booker {
    fn bump(&mut self, k: i32, d: i32) {
        let e = self.delta.entry(k).or_default();
        *e += d;
        if *e == 0 {
            self.delta.remove(&k);
        }
    }
    fn max_overlap(&self) -> usize {
        let (mut cur, mut best) = (0, 0);
        for d in self.delta.values() {
            cur += d;
            best = best.max(cur);
        }
        best as usize
    }
    /// Book unless the overlap would exceed `limit`; returns whether it was booked.
    fn try_book(&mut self, s: i32, e: i32, limit: usize) -> bool {
        self.bump(s, 1);
        self.bump(e, -1);
        if self.max_overlap() > limit {
            self.bump(s, -1);
            self.bump(e, 1);
            return false;
        }
        true
    }
}
fn q7() {
    let mut b = Booker::default();
    assert!(b.try_book(10, 20, 1) && !b.try_book(15, 25, 1) && b.try_book(20, 30, 1));
    let mut b2 = Booker::default();
    assert!(
        b2.try_book(10, 20, 2)
            && b2.try_book(50, 60, 2)
            && b2.try_book(10, 40, 2)
            && !b2.try_book(5, 15, 2)
            && b2.try_book(5, 10, 2)
            && b2.try_book(25, 55, 2)
    );
    let mut r = Rng(0x6007);
    for limit in [1usize, 2, 3] {
        for _ in 0..300 {
            let (mut b, mut booked): (Booker, Vec<Iv>) = (Booker::default(), vec![]);
            for _ in 0..30 {
                let s = r.int(0, 30);
                let e = s + r.int(1, 8);
                let mut trial = booked.clone();
                trial.push((s, e));
                let want = depth_brute(&trial) <= limit;
                assert_eq!(b.try_book(s, e, limit), want);
                if want {
                    booked.push((s, e));
                }
                assert_eq!(b.max_overlap(), depth_brute(&booked));
            }
            assert!(
                b.delta.values().all(|&d| d != 0),
                "no phantom zero entries after rollbacks"
            );
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// Q8. Car pooling. Interviewer: "trips[i] = [passengers, from, to]; a car with `capacity` seats drives one way. Can all trips be served?" Approach: difference array / sorted map: +p at `from`,
// -p at `to`; sweep in order; at the same coordinate dropoffs (negative deltas) happen BEFORE pickups, which the signed-key sort gives for free if events are sorted as (position, delta).
// O(n log n), or O(max coordinate) with a counting array. Rust wrinkle: `Vec<(i32, i32)>` of (pos, delta) sorts lexicographically, -p < +q so drop-offs come first; use i64 for the running sum if p can be large.
// Follow-ups: same idea answers "minimum capacity needed", and the room problem Q4 is the p = 1 case.
// ---------------------------------------------------------------------------------------------------------------------
fn car_pooling(trips: &[(i32, i32, i32)], capacity: i32) -> bool {
    let mut ev: Vec<(i32, i32)> = trips
        .iter()
        .flat_map(|&(p, from, to)| [(from, p), (to, -p)])
        .collect();
    ev.sort();
    let mut load = 0i64;
    ev.into_iter().all(|(_, d)| {
        load += d as i64;
        load <= capacity as i64
    })
}
fn car_pooling_brute(trips: &[(i32, i32, i32)], capacity: i32) -> bool {
    (0..=60).all(|x| {
        trips
            .iter()
            .filter(|&&(_, f, t)| f <= x && x < t)
            .map(|&(p, _, _)| p)
            .sum::<i32>()
            <= capacity
    })
}
fn q8() {
    assert!(!car_pooling(&[(2, 1, 5), (3, 3, 7)], 4) && car_pooling(&[(2, 1, 5), (3, 3, 7)], 5));
    assert!(car_pooling(&[(3, 2, 7), (3, 7, 9), (8, 3, 9)], 11));
    let mut r = Rng(0x6008);
    for _ in 0..2000 {
        let trips: Vec<(i32, i32, i32)> = (0..1 + r.below(6))
            .map(|_| {
                let f = r.int(0, 40);
                (r.int(1, 5), f, f + r.int(1, 15))
            })
            .collect();
        let cap = r.int(1, 12);
        assert_eq!(
            car_pooling(&trips, cap),
            car_pooling_brute(&trips, cap),
            "{trips:?} cap {cap}"
        );
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// Q9. Interval list intersections. Interviewer: "Two lists of closed, sorted, pairwise-disjoint intervals; return their intersection." Approach: two pointers; the overlap of A[i] and B[j] is
// [max(starts), min(ends)] when non-empty (<=: a shared endpoint counts); then advance the pointer whose interval ends first (it cannot meet anything else). O(m + n).
// Rust wrinkle: `if a[i].1 < b[j].1 { i += 1 } else { j += 1 }` as one expression statement; no `unwrap`/index panics because the loop condition guards both indices.
// Follow-ups: union of two lists, difference, k lists (heap), intervals on a BTreeMap with range queries.
// ---------------------------------------------------------------------------------------------------------------------
fn interval_intersection(a: &[Iv], b: &[Iv]) -> Vec<Iv> {
    let (mut i, mut j, mut out) = (0, 0, Vec::new());
    while i < a.len() && j < b.len() {
        let (lo, hi) = (a[i].0.max(b[j].0), a[i].1.min(b[j].1));
        if lo <= hi {
            out.push((lo, hi));
        }
        if a[i].1 < b[j].1 { i += 1 } else { j += 1 }
    }
    out
}
fn q9() {
    assert_eq!(
        interval_intersection(
            &[(0, 2), (5, 10), (13, 23), (24, 25)],
            &[(1, 5), (8, 12), (15, 24), (25, 26)]
        ),
        [(1, 2), (5, 5), (8, 10), (15, 23), (24, 24), (25, 25)]
    );
    assert_eq!(interval_intersection(&[], &[(1, 2)]), []);
    let mut r = Rng(0x6009);
    for _ in 0..2000 {
        let (na, nb) = (r.below(7), r.below(7));
        // Closed and strictly separated: merge treats touching as overlapping, so the result has gaps.
        let a = merge(rand_ivs(&mut r, na, 30, 5, 0));
        let b = merge(rand_ivs(&mut r, nb, 30, 5, 0));
        let mut brute: Vec<Iv> = a
            .iter()
            .flat_map(|&x| {
                b.iter().filter_map(move |&y| {
                    let (lo, hi) = (x.0.max(y.0), x.1.min(y.1));
                    (lo <= hi).then_some((lo, hi))
                })
            })
            .collect();
        brute.sort();
        assert_eq!(interval_intersection(&a, &b), brute);
    }
}

fn main() {
    q6();
    println!("Q6: ok");
    q7();
    println!("Q7: ok");
    q8();
    println!("Q8: ok");
    q9();
    println!("Q9: ok");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn calendar_two_allows_a_double_but_not_a_triple_booking() {
        let mut b = Booker {
            delta: BTreeMap::new(),
        };
        assert!(b.try_book(10, 20, 2));
        assert!(b.try_book(50, 60, 2));
        assert!(b.try_book(10, 40, 2));
        assert!(!b.try_book(5, 15, 2));
        assert!(
            b.try_book(5, 10, 2),
            "end times are open: [5, 10) does not touch [10, 20)"
        );
    }

    #[test]
    fn car_pooling_and_intersections_examples() {
        assert!(!car_pooling(&[(2, 1, 5), (3, 3, 7)], 4));
        assert!(
            car_pooling(&[(2, 1, 5), (3, 5, 7)], 3),
            "drop-off happens before pick-up"
        );
        assert_eq!(
            interval_intersection(&[(0, 2), (5, 10)], &[(1, 5), (8, 12)]),
            [(1, 2), (5, 5), (8, 10)]
        );
    }
}
