//! RECIPE 640 (interview): interval interview questions in Rust: merge, insert, remove the fewest, meeting rooms, burst balloons with arrows (sort + sweep), each checked against a brute-force oracle.
//! LEVEL: intermediate
//! Use in: coding interviews (LeetCode "intervals" tag), calendar and scheduling code, merging time windows.   Run: cargo run --release --example intervals_greedy_bit_questions
//! COMMON USES: calendar and meeting-room booking, merging log or time windows, activity selection, counting the rooms a schedule needs.
#![allow(dead_code)]
//! Read: https://www.techinterviewhandbook.org/grind75 (confirmed reachable, HTTP 200) , https://neetcode.io/practice (HTTP 200) , https://graphics.stanford.edu/~seander/bithacks.html ,
//! https://doc.rust-lang.org/std/primitive.u32.html , https://doc.rust-lang.org/std/primitive.slice.html#method.sort_by_key
//! FREQUENCY TAGS ARE EDITORIAL JUDGMENT: the LeetCode problem-list pages answered HTTP 403 to curl, so per-company counts could not be confirmed. The question SELECTION follows the
//! interval/greedy/bit sections of the Grind 75 and NeetCode lists linked above (pages reachable; the exact membership of each problem was not machine-checked), and `[asked: ...]` is my own estimate.
//! See also: examples/algorithms/greedy_and_interval_algorithms.rs and greedy_and_interval_algorithms_rooms_and_calendars.rs (the proofs and counterexamples behind these),
//! examples/interview/heaps_streams_scheduling_questions.rs (Q18/Q19 task scheduler and meeting rooms with heaps).
//! Part 1 of 5 of the interval, greedy and bit questions. Next: intervals_sweep_questions.rs (Q6-Q9).
//!
//! TRY NEXT:
//!   - [S] In `q5` replace `sort_by_key(|p| p.1)` by a comparator `|a, b| (a.1 - b.1).cmp(&0)`-style subtraction and run the extreme-coordinate test: which input panics in debug or silently misorders in release?
//!   - [A] PROJECT: write a tiny shift-scheduler: parse shifts into intervals, use `q1` here and `q6` in intervals_sweep_questions.rs to find coverage gaps, `q4` for the rooms needed, and `q8` (intervals_sweep_questions.rs) for capacity checks, then fuzz it against the `greedy_and_interval_algorithms` oracles (copy `depth_brute`).
//!
//! QUESTION BANK
//! Q1. Merge intervals (LC 56): given a list of [start, end] intervals, merge all overlapping ones. [Medium] [asked: very common]
//! Q2. Insert interval (LC 57): insert a new interval into a sorted, non-overlapping list and merge if needed. [Medium] [asked: very common]
//! Q3. Non-overlapping intervals (LC 435): the minimum number of intervals to remove so the rest do not overlap. [Medium] [asked: common]
//! Q4. Meeting rooms I and II (LC 252, 253): can one person attend all meetings, and how many rooms are needed? [Medium] [asked: very common]
//! Q5. Minimum number of arrows to burst balloons (LC 452). [Medium] [asked: common]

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
fn overlap_open((a, b): Iv, (c, d): Iv) -> bool {
    a < d && c < b
}
fn overlap_closed((a, b): Iv, (c, d): Iv) -> bool {
    a <= d && c <= b
}
/// Oracle shared by several questions: the most intervals alive at one integer point (half-open).
fn depth_brute(v: &[Iv]) -> usize {
    v.iter()
        .map(|p| v.iter().filter(|x| x.0 <= p.0 && p.0 < x.1).count())
        .max()
        .unwrap_or(0)
}

// ---------------------------------------------------------------------------------------------------------------------
// Q1. Merge intervals. Interviewer: "Given intervals [[1,3],[2,6],[8,10],[15,18]] return [[1,6],[8,10],[15,18]]. What if the input is unsorted? What about [1,4],[4,5]?"
// Approach: sort by start, sweep keeping the last output interval; if next.start <= last.end extend last.end = max(last.end, next.end) else push. O(n log n) time, O(n) output.
// Rust wrinkle: `sort_by_key(|x| x.0)` (no subtraction comparator, see Q29); `out.last_mut()` gives `&mut` to extend in place with no index juggling. The `max` matters: [1,10],[2,3].
// Interviewer looks for: asking closed vs half-open (touching merges here), the `max`, empty input, a single interval. Follow-ups: streaming merges (BTreeMap keyed by start), merge in place, count components.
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
/// Oracle: repeatedly merge ANY overlapping pair until none remain.
fn merge_oracle(v: &[Iv]) -> Vec<Iv> {
    let mut v = v.to_vec();
    'again: loop {
        for i in 0..v.len() {
            for j in i + 1..v.len() {
                if overlap_closed(v[i], v[j]) {
                    let m = (v[i].0.min(v[j].0), v[i].1.max(v[j].1));
                    v.swap_remove(j);
                    v[i] = m;
                    continue 'again;
                }
            }
        }
        v.sort();
        return v;
    }
}
fn q1() {
    assert_eq!(
        merge(vec![(1, 3), (2, 6), (8, 10), (15, 18)]),
        [(1, 6), (8, 10), (15, 18)]
    );
    assert_eq!(merge(vec![(1, 4), (4, 5)]), [(1, 5)]);
    assert_eq!(merge(vec![(1, 10), (2, 3)]), [(1, 10)]);
    assert_eq!(merge(vec![]), []);
    let mut r = Rng(0x6001);
    for _ in 0..2000 {
        let n = r.below(12);
        let v = rand_ivs(&mut r, n, 25, 6, 0);
        assert_eq!(merge(v.clone()), merge_oracle(&v), "{v:?}");
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// Q2. Insert interval. Interviewer: "The list is sorted and non-overlapping; insert one more in O(n) without re-sorting."
// Approach: three phases with one index: copy intervals that end before the new one starts; absorb every interval that starts at or before new.end (min of starts, max of ends); copy the rest.
// O(n) time. Rust wrinkle: `extend_from_slice(&list[i..])` copies the tail in one call; avoid `Vec::insert` in a loop (O(n) each). Mistakes: using `<` where touching intervals must merge; forgetting the tail.
// Follow-ups: do it with binary search to find the window (still O(n) to write out, but O(log n) to locate: use a BTreeMap for O(log n) overall), delete an interval range.
// ---------------------------------------------------------------------------------------------------------------------
fn insert_interval(list: &[Iv], new: Iv) -> Vec<Iv> {
    let mut out = Vec::with_capacity(list.len() + 1);
    let (mut cur, mut i) = (new, 0);
    while i < list.len() && list[i].1 < cur.0 {
        out.push(list[i]);
        i += 1;
    }
    while i < list.len() && list[i].0 <= cur.1 {
        cur = (cur.0.min(list[i].0), cur.1.max(list[i].1));
        i += 1;
    }
    out.push(cur);
    out.extend_from_slice(&list[i..]);
    out
}
fn q2() {
    assert_eq!(insert_interval(&[(1, 3), (6, 9)], (2, 5)), [(1, 5), (6, 9)]);
    assert_eq!(insert_interval(&[], (5, 7)), [(5, 7)]);
    assert_eq!(insert_interval(&[(1, 5)], (2, 3)), [(1, 5)]);
    let mut r = Rng(0x6002);
    for _ in 0..2000 {
        let n = r.below(10);
        let base = merge(rand_ivs(&mut r, n, 30, 5, 0));
        let new = rand_ivs(&mut r, 1, 30, 6, 0)[0];
        let mut all = base.clone();
        all.push(new);
        assert_eq!(insert_interval(&base, new), merge_oracle(&all));
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// Q3. Non-overlapping intervals. Interviewer: "Minimum removals so no two intervals overlap?" Approach: this is activity selection in disguise: keep the maximum number of compatible
// intervals = sort by END, take an interval if start >= last kept end; answer = n - kept. EXCHANGE ARGUMENT: the interval ending first leaves the most room. O(n log n).
// Rust wrinkle: sort by end with `sort_by_key(|x| x.1)`; initialise `last_end` with `i32::MIN` (not 0, coordinates may be negative). Touching intervals ([1,2],[2,3]) do NOT overlap here.
// Wrong greedies interviewers probe: sort by start (a long interval blocks many), or shortest first. Follow-ups: weighted version needs DP; return which intervals to remove.
// ---------------------------------------------------------------------------------------------------------------------
fn erase_overlap(mut v: Vec<Iv>) -> usize {
    v.sort_by_key(|x| x.1);
    let (mut last_end, mut kept) = (i32::MIN, 0);
    for x in &v {
        if x.0 >= last_end {
            kept += 1;
            last_end = x.1;
        }
    }
    v.len() - kept
}
fn erase_overlap_brute(v: &[Iv]) -> usize {
    let n = v.len();
    let best = (0u32..1 << n)
        .filter(|&m| {
            let sel: Vec<Iv> = (0..n).filter(|&i| m >> i & 1 == 1).map(|i| v[i]).collect();
            sel.iter()
                .enumerate()
                .all(|(i, &a)| sel[i + 1..].iter().all(|&b| !overlap_open(a, b)))
        })
        .map(|m| m.count_ones() as usize)
        .max()
        .unwrap();
    n - best
}
fn q3() {
    assert_eq!(erase_overlap(vec![(1, 2), (2, 3), (3, 4), (1, 3)]), 1);
    assert_eq!(erase_overlap(vec![(1, 2), (1, 2), (1, 2)]), 2);
    assert_eq!(erase_overlap(vec![(1, 2), (2, 3)]), 0);
    let mut r = Rng(0x6003);
    for _ in 0..1500 {
        let n = r.below(10);
        let v = rand_ivs(&mut r, n, 14, 6, 1);
        assert_eq!(erase_overlap(v.clone()), erase_overlap_brute(&v), "{v:?}");
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// Q4. Meeting rooms. I (252): can one person attend all? Sort by start, any next.start < prev.end means no. II (253): minimum rooms = maximum overlap. Approach: sort STARTS and ENDS
// separately and walk two pointers: a start before the earliest unreleased end needs a new room, otherwise reuse (end <= start frees it). O(n log n). No heap needed.
// Rust wrinkle: two `Vec<i32>` sorted with `sort_unstable()`; the comparison `starts[i] < ends[j]` (strict) encodes half-open meetings. Mistake: `<=` double-counts back-to-back meetings.
// Follow-ups: return the room assignment (heap of (end, room), see greedy_and_interval_algorithms_rooms_and_calendars.rs), the busiest room, online arrivals (BTreeMap of +1/-1 deltas).
// ---------------------------------------------------------------------------------------------------------------------
fn can_attend_all(mut v: Vec<Iv>) -> bool {
    v.sort_by_key(|x| x.0);
    v.windows(2).all(|w| w[0].1 <= w[1].0)
}
fn min_meeting_rooms(v: &[Iv]) -> usize {
    let mut starts: Vec<i32> = v.iter().map(|x| x.0).collect();
    let mut ends: Vec<i32> = v.iter().map(|x| x.1).collect();
    starts.sort_unstable();
    ends.sort_unstable();
    let (mut rooms, mut best, mut j) = (0usize, 0usize, 0);
    for &s in &starts {
        while ends[j] <= s {
            j += 1; // a meeting that already ended frees its room (j never passes the number of starts handled)
            rooms -= 1;
        }
        rooms += 1;
        best = best.max(rooms);
    }
    best
}
fn q4() {
    assert!(
        can_attend_all(vec![(7, 10), (2, 4)]) && !can_attend_all(vec![(0, 30), (5, 10), (15, 20)])
    );
    assert!(can_attend_all(vec![(1, 2), (2, 3)]), "back to back is fine");
    assert_eq!(min_meeting_rooms(&[(0, 30), (5, 10), (15, 20)]), 2);
    assert_eq!(min_meeting_rooms(&[(7, 10), (2, 4)]), 1);
    assert_eq!(min_meeting_rooms(&[(1, 2), (2, 3)]), 1);
    let mut r = Rng(0x6004);
    for _ in 0..2000 {
        let n = 1 + r.below(15);
        let v = rand_ivs(&mut r, n, 20, 7, 1);
        assert_eq!(min_meeting_rooms(&v), depth_brute(&v), "{v:?}");
        let pairwise_ok = v
            .iter()
            .enumerate()
            .all(|(i, &a)| v[i + 1..].iter().all(|&b| !overlap_open(a, b)));
        assert_eq!(can_attend_all(v.clone()), pairwise_ok);
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// Q5. Minimum arrows. Interviewer: "Balloons are horizontal [xstart, xend]; an arrow at x bursts every balloon with xstart <= x <= xend. Fewest arrows?" Approach: sort by END; shoot at the
// first balloon's end; skip every balloon that starts at or before that x; the next uncovered balloon needs a new arrow. EXCHANGE: shifting an arrow right to the earliest end loses nothing.
// Rust wrinkle: the famous trap: coordinates reach i32::MIN and i32::MAX, so a comparator `|a, b| a.1 - b.1` OVERFLOWS (panics in debug, wrong in release). `sort_by_key(|p| p.1)` is immune.
// Note closed intervals: touching balloons share an arrow, unlike meeting rooms. Follow-ups: weighted balloons, 2-D, return the arrow positions.
// ---------------------------------------------------------------------------------------------------------------------
fn find_min_arrow_shots(mut pts: Vec<Iv>) -> usize {
    pts.sort_by_key(|p| p.1);
    let (mut arrows, mut last) = (0, None::<i32>);
    for (s, e) in pts {
        if last.is_none_or(|x| x < s) {
            arrows += 1;
            last = Some(e);
        }
    }
    arrows
}
fn arrows_brute(pts: &[Iv]) -> usize {
    (0u32..1 << 11)
        .filter(|&m| pts.iter().all(|&(s, e)| (s..=e).any(|x| m >> x & 1 == 1)))
        .map(|m| m.count_ones() as usize)
        .min()
        .unwrap()
}
fn q5() {
    assert_eq!(
        find_min_arrow_shots(vec![(10, 16), (2, 8), (1, 6), (7, 12)]),
        2
    );
    assert_eq!(
        find_min_arrow_shots(vec![(1, 2), (3, 4), (5, 6), (7, 8)]),
        4
    );
    assert_eq!(
        find_min_arrow_shots(vec![(1, 2), (2, 3), (3, 4), (4, 5)]),
        2
    );
    assert_eq!(
        find_min_arrow_shots(vec![(i32::MIN, i32::MAX), (0, 6)]),
        1,
        "extreme coordinates: no subtraction in the comparator"
    );
    assert_eq!(find_min_arrow_shots(vec![]), 0);
    let mut r = Rng(0x6005);
    for _ in 0..1500 {
        let n = 1 + r.below(8);
        let v: Vec<Iv> = (0..n)
            .map(|_| {
                let s = r.int(0, 10);
                (s, (s + r.int(0, 4)).min(10))
            })
            .collect();
        assert_eq!(find_min_arrow_shots(v.clone()), arrows_brute(&v), "{v:?}");
    }
}

fn main() {
    q1();
    println!("Q1: ok");
    q2();
    println!("Q2: ok");
    q3();
    println!("Q3: ok");
    q4();
    println!("Q4: ok");
    q5();
    println!("Q5: ok");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn merge_and_insert_examples() {
        assert_eq!(
            merge(vec![(8, 10), (1, 3), (15, 18), (2, 6)]),
            [(1, 6), (8, 10), (15, 18)]
        );
        assert_eq!(
            merge(vec![(1, 4), (4, 5)]),
            [(1, 5)],
            "touching intervals merge"
        );
        assert_eq!(insert_interval(&[(1, 3), (6, 9)], (2, 5)), [(1, 5), (6, 9)]);
    }

    #[test]
    fn rooms_and_arrows_examples() {
        assert_eq!(min_meeting_rooms(&[(0, 30), (5, 10), (15, 20)]), 2);
        assert!(!can_attend_all(vec![(0, 30), (5, 10)]));
        assert_eq!(
            find_min_arrow_shots(vec![(10, 16), (2, 8), (1, 6), (7, 12)]),
            2
        );
        assert_eq!(erase_overlap(vec![(1, 2), (2, 3), (3, 4), (1, 3)]), 1);
    }
}
