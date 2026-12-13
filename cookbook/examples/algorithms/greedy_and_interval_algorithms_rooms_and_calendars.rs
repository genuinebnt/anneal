//! RECIPE 5360 (algorithms): interval partitioning: minimum meeting rooms (sweep and heap), a conflict-free room assignment, and My Calendar I, II and III.
//! LEVEL: intermediate
//! Use in: schedulers, calendars and booking systems, resource allocation, interview "intervals" tags.   Run: cargo run --release --example greedy_and_interval_algorithms_rooms_and_calendars
//! COMMON USES: meeting-room and CPU/job scheduling, calendar double-booking checks (booking systems), peak concurrency in request logs,
//! how many servers, gates or licences a schedule needs.
#![allow(dead_code)]
//!
//! WHAT: both sections ask one question: how deep do the intervals stack? Section 2 finds the fewest rooms for a set of meetings. The answer is
//! the depth (the most meetings alive at one instant), and a greedy that hands each meeting any free room never needs more. Section 5 asks it
//! online, one booking at a time: refuse a double booking (I), refuse a triple booking (II), report the deepest overlap so far (III).
//! Every algorithm is checked against a brute-force or DP optimum on hundreds to thousands of seeded random instances. For
//! each classic trap, the plausible-but-wrong greedy runs on the same instances, so the program FINDS a counterexample (and
//! asserts that the correct greedy never loses). Seeing the failure is the point: "greedy works here" is a theorem, not a feeling.
//! Conventions: intervals are HALF-OPEN [s, e); a meeting that ends at 10 and one that starts at 10 can share a room.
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
//! See also: examples/interview/intervals_greedy_bit_questions.rs (meeting rooms as an interview question) and
//! examples/interview/heaps_streams_scheduling_questions.rs (Q19 meeting rooms II, the heap-centred writeup).
//! Read: Kleinberg and Tardos, Algorithm Design, chapter 4 (greedy): https://www.cs.princeton.edu/~wayne/kleinberg-tardos/pearson/04GreedyAlgorithms-2x2.pdf
//! Jeff Erickson, Algorithms, chapter 4 (greedy): https://jeffe.cs.illinois.edu/teaching/algorithms/book/04-greedy.pdf
//!
//! TRY NEXT:
//!   - [S] In `rooms_sweep`, process an end and a start at the same time in the other order (start first). Which instances now need one room too many?
//!   - [M] Give `MyCalendar3` a `cancel(start, end)` and keep the max-overlap answer right; test it against the naive recomputation the section already uses.
//!   - [A] PROJECT: build a booking service: `MyCalendar` from section 5 as the core, keep the bookings in a skip-list or B-tree from examples/data_structures (pick the one you like), shard rooms with `schedule_rooms`, and fuzz it against the naive list oracle with 100k random requests.

use std::cmp::Reverse;
use std::collections::{BTreeMap, BinaryHeap};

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
// 2. Interval partitioning / minimum meeting rooms. Answer = maximum depth (most intervals alive at one instant).
//    PROOF: depth is a lower bound (they all need different rooms at that instant); processing by start time and giving each interval any free room never needs more than depth rooms,
//    because when interval k starts and finds all rooms busy, those rooms plus k are alive at once, so depth >= rooms used.
// =====================================================================================================================
fn rooms_sweep(v: &[Iv]) -> usize {
    // Events: (time, delta). Sorting puts -1 (end) before +1 (start) at equal time, which is exactly the half-open rule.
    let mut ev: Vec<(i32, i32)> = v.iter().flat_map(|x| [(x.s, 1), (x.e, -1)]).collect();
    ev.sort();
    let (mut cur, mut best) = (0, 0);
    for (_, d) in ev {
        cur += d;
        best = best.max(cur);
    }
    best as usize
}
/// Heap version that also produces the assignment: min-heap of (end time, room id).
fn schedule_rooms(v: &[Iv]) -> Vec<usize> {
    let mut order: Vec<usize> = (0..v.len()).collect();
    order.sort_by_key(|&i| v[i].s);
    let mut heap: BinaryHeap<Reverse<(i32, usize)>> = BinaryHeap::new();
    let mut room_of = vec![0; v.len()];
    let mut rooms = 0;
    for i in order {
        let room = match heap.peek() {
            Some(&Reverse((end, room))) if end <= v[i].s => {
                heap.pop();
                room
            }
            _ => {
                rooms += 1;
                rooms - 1
            }
        };
        room_of[i] = room;
        heap.push(Reverse((v[i].e, room)));
    }
    room_of
}
fn depth_brute(v: &[Iv]) -> usize {
    v.iter()
        .map(|p| v.iter().filter(|x| x.s <= p.s && p.s < x.e).count())
        .max()
        .unwrap_or(0)
}

fn section2_rooms() {
    let mut r = Rng(0x600D);
    for _ in 0..1500 {
        let n = r.below(40) as usize;
        let v = rand_ivs(&mut r, n, 30, 10, 1);
        let depth = depth_brute(&v);
        assert_eq!(rooms_sweep(&v), depth);
        let assign = schedule_rooms(&v);
        let used = assign.iter().max().map_or(0, |m| m + 1);
        assert_eq!(used, depth, "heap schedule uses exactly depth rooms");
        for i in 0..v.len() {
            for j in i + 1..v.len() {
                assert!(
                    assign[i] != assign[j] || !overlaps_open(v[i], v[j]),
                    "two overlapping meetings share a room"
                );
            }
        }
    }
    assert_eq!(
        rooms_sweep(&[iv(0, 5), iv(5, 10)]),
        1,
        "touching half-open intervals share a room"
    );
    println!(
        "2. rooms: sweep and heap agree with max-depth brute force; assignments conflict-free on 1500 instances"
    );
}

// =====================================================================================================================
// 5. Calendar booking. My Calendar I: no double booking (BTreeMap neighbour check). II: no TRIPLE booking. III: report the max overlap after each booking.
// =====================================================================================================================
#[derive(Default)]
struct MyCalendar1 {
    by_start: BTreeMap<i32, i32>, // start -> end, always pairwise disjoint
}
impl MyCalendar1 {
    fn book(&mut self, s: i32, e: i32) -> bool {
        // Only two neighbours can conflict in a disjoint set: the last booking starting at or before s, and the first starting after s.
        if let Some((_, &pe)) = self.by_start.range(..=s).next_back()
            && pe > s
        {
            return false;
        }
        if let Some((&ns, _)) = self.by_start.range(s..).next()
            && ns < e
        {
            return false;
        }
        self.by_start.insert(s, e);
        true
    }
}
#[derive(Default)]
struct MyCalendar2 {
    singles: Vec<Iv>,
    doubles: Vec<Iv>,
}
impl MyCalendar2 {
    fn book(&mut self, s: i32, e: i32) -> bool {
        let new = iv(s, e);
        if self.doubles.iter().any(|&d| overlaps_open(d, new)) {
            return false;
        }
        for &x in &self.singles {
            if overlaps_open(x, new) {
                self.doubles.push(iv(x.s.max(s), x.e.min(e)));
            }
        }
        self.singles.push(new);
        true
    }
}
#[derive(Default)]
struct MyCalendar3 {
    delta: BTreeMap<i32, i32>,
}
impl MyCalendar3 {
    fn book(&mut self, s: i32, e: i32) -> usize {
        *self.delta.entry(s).or_default() += 1;
        *self.delta.entry(e).or_default() -= 1;
        let (mut cur, mut best) = (0, 0);
        for d in self.delta.values() {
            cur += d; // BTreeMap iterates in key order; at one key start and end deltas are already netted, which is the half-open rule
            best = best.max(cur);
        }
        best as usize
    }
}
fn section5_calendar() {
    let mut r = Rng(0xCA1);
    for _ in 0..400 {
        let (mut c1, mut c2, mut c3) = (
            MyCalendar1::default(),
            MyCalendar2::default(),
            MyCalendar3::default(),
        );
        let (mut list1, mut list2, mut list3): (Vec<Iv>, Vec<Iv>, Vec<Iv>) =
            (vec![], vec![], vec![]);
        for _ in 0..40 {
            let s = r.range(0, 40) as i32;
            let e = s + r.range(1, 8) as i32;
            // I: naive list check
            let ok1 = list1.iter().all(|&x| !overlaps_open(x, iv(s, e)));
            assert_eq!(c1.book(s, e), ok1);
            if ok1 {
                list1.push(iv(s, e));
            }
            // II: allowed iff max depth stays <= 2
            let mut trial = list2.clone();
            trial.push(iv(s, e));
            let ok2 = depth_brute(&trial) <= 2;
            assert_eq!(c2.book(s, e), ok2);
            if ok2 {
                list2.push(iv(s, e));
            }
            // III: max depth of everything booked so far
            list3.push(iv(s, e));
            assert_eq!(c3.book(s, e), depth_brute(&list3));
        }
    }
    let mut c = MyCalendar1::default();
    assert!(
        c.book(10, 20) && !c.book(15, 25) && c.book(20, 30),
        "touching bookings are fine"
    );
    println!("5. calendars I/II/III match naive recomputation on 400 sessions of 40 bookings");
}

fn main() {
    section2_rooms();
    section5_calendar();
    println!("all meeting-room and calendar sections verified");
}
