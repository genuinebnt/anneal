//! RECIPE 4725 (interview): heaps over time: median of a stream (two heaps), task scheduler, reorganize string, meeting rooms II, smallest range.
//! LEVEL: intermediate
//! Use in: coding interviews (LeetCode heap tag); keeping a running answer while items arrive or time moves on.   Run: cargo run --release --example heaps_streams_scheduling_questions
//! COMMON USES: streaming statistics, task schedulers, room and resource booking, merging sorted feeds.
#![allow(dead_code)]
//! Read: https://www.techinterviewhandbook.org/grind75 , https://interviewing.io/rust-interview-questions , https://dev.to/seanchen1991/implementing-an-lru-cache-in-rust-33pp ,
//! https://rust-unofficial.github.io/too-many-lists/ , https://www.techinterview.org/post/3233460609/linked-list-interview-patterns/
//!
//! QUESTION BANK (a generator reads these lines; the stacks, queues and heaps set below shares one numbering)
//! Q17. Find the median of a data stream (two heaps) and the median of every sliding window. [Hard] [asked: very common]
//! Q18. Task scheduler with cooldown, and reorganize a string so no two neighbours are equal (heap + greedy). [Medium] [asked: common]
//! Q19. Meeting rooms II: the minimum number of rooms for a set of intervals. [Medium] [asked: very common]
//! Q22. Smallest range that includes at least one number from each of k sorted lists. [Hard] [asked: occasional]
//!
//! THE SET: the stacks, queues and heaps questions are split by pattern, one file each. A note such as "(Q2)"
//! means that question, in whichever file holds it:
//!   stacks_parsing_questions            parsing with a stack: Q1 Q4 Q5 Q6 Q7
//!   stacks_queues_design_questions      designing stacks and queues: Q2 Q3 Q12 Q13
//!   stacks_monotonic_deque_questions    monotonic stacks and deques: Q8 Q9 Q10 Q11
//!   heaps_top_k_merge_questions         top k and k-way merge: Q14 Q15 Q16 Q20 Q21
//!   heaps_streams_scheduling_questions  medians and scheduling: Q17 Q18 Q19 Q22
//!   stacks_queues_heaps_questions       building a heap: Q23 Q24 Q25

use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap, VecDeque};

// ---------------------------------------------------------------------------------------------------------------------
// Plumbing: seeded xorshift and random vector helper.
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
    fn range(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
    fn int(&mut self, lo: i32, hi: i32) -> i32 {
        lo + (self.next() % (hi - lo + 1) as u64) as i32
    }
}
fn rand_vec(r: &mut Rng, max_len: usize, lo: i32, hi: i32) -> Vec<i32> {
    let n = r.range(max_len + 1);
    (0..n).map(|_| r.int(lo, hi)).collect()
}

// ---------------------------------------------------------------------------------------------------------------------
// Q17. (a) Median of a data stream: add_num(x) and find_median() interleaved, 1e5 calls. Two heaps: a MAX-heap `lo` of the smaller half and a
// MIN-heap `hi` of the larger half, sizes equal or `lo` has one more. add: push to lo, move lo's max to hi, then rebalance so lo.len() >=
// hi.len(). median = lo.top (odd) or the average of both tops (even). add O(log n), median O(1), O(n) space. (b) Sliding window median: keep
// the window in a SORTED Vec (binary search to insert/remove, O(k) shifting but a tiny constant) or two heaps with lazy deletion (O(log k)
// amortised, fiddly); the sorted-Vec version is what to write in an interview unless k is huge. Rust wrinkle: `BinaryHeap<i32>` is the
// max-heap, `BinaryHeap<Reverse<i32>>` the min-heap; `partition_point` is the binary search; the result type is f64 (exact for halves).
// Mistakes: unbalanced heaps after adding to the wrong side first; integer-division average (loses .5); lazy deletion bookkeeping errors.
// ---------------------------------------------------------------------------------------------------------------------
struct MedianFinder {
    lo: BinaryHeap<i32>,
    hi: BinaryHeap<Reverse<i32>>,
}
impl MedianFinder {
    fn new() -> Self {
        MedianFinder {
            lo: BinaryHeap::new(),
            hi: BinaryHeap::new(),
        }
    }
    fn add_num(&mut self, x: i32) {
        self.lo.push(x);
        let m = self.lo.pop().unwrap();
        self.hi.push(Reverse(m));
        if self.hi.len() > self.lo.len() {
            self.lo.push(self.hi.pop().unwrap().0);
        }
    }
    fn median(&self) -> Option<f64> {
        let l = *self.lo.peek()? as f64;
        Some(if self.lo.len() > self.hi.len() {
            l
        } else {
            (l + self.hi.peek().unwrap().0 as f64) / 2.0
        })
    }
}
fn sliding_median(v: &[i32], k: usize) -> Vec<f64> {
    let mut win: Vec<i32> = Vec::with_capacity(k);
    let mut out = vec![];
    for i in 0..v.len() {
        let p = win.partition_point(|&x| x < v[i]);
        win.insert(p, v[i]);
        if i >= k {
            let q = win.partition_point(|&x| x < v[i - k]);
            win.remove(q);
        }
        if i + 1 >= k {
            out.push(if k % 2 == 1 {
                win[k / 2] as f64
            } else {
                (win[k / 2 - 1] as f64 + win[k / 2] as f64) / 2.0
            });
        }
    }
    out
}
fn median_of(sorted: &[i32]) -> f64 {
    let n = sorted.len();
    if n % 2 == 1 {
        sorted[n / 2] as f64
    } else {
        (sorted[n / 2 - 1] as f64 + sorted[n / 2] as f64) / 2.0
    }
}
fn q17() {
    let mut m = MedianFinder::new();
    assert_eq!(m.median(), None);
    m.add_num(1);
    m.add_num(2);
    assert_eq!(m.median(), Some(1.5));
    m.add_num(3);
    assert_eq!(m.median(), Some(2.0));
    let mut r = Rng(0x2011);
    for _ in 0..2000 {
        let v = rand_vec(&mut r, 25, -9, 9);
        let (mut mf, mut seen) = (MedianFinder::new(), vec![]);
        for &x in &v {
            mf.add_num(x);
            seen.push(x);
            let mut s = seen.clone();
            s.sort();
            assert_eq!(mf.median(), Some(median_of(&s)));
        }
        if v.is_empty() {
            continue;
        }
        let k = 1 + r.range(v.len());
        let want: Vec<f64> = v
            .windows(k)
            .map(|w| {
                let mut s = w.to_vec();
                s.sort();
                median_of(&s)
            })
            .collect();
        assert_eq!(sliding_median(&v, k), want);
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// Q18. (a) Task scheduler: tasks 'A'..'Z', each takes 1 unit, the SAME task needs at least n units between runs; idle slots allowed; return the
// least total time. ["A","A","A","B","B","B"], n=2 -> 8 (A B _ A B _ A B). Greedy with a max-heap of remaining counts and a cooldown queue:
// each tick run the most frequent ready task; it re-enters the heap after n+1 ticks. O(T log 26). (A closed form also exists:
// max(len, (maxfreq-1)*(n+1) + number_of_tasks_with_maxfreq), used as the oracle.) (b) Reorganize string: rearrange so no two adjacent
// characters are equal or return None: always place the most frequent character that is not the previous one: pop the top, hold it
// out for one step, push the held one back. Possible iff maxfreq <= (len+1)/2. Rust wrinkle: `BinaryHeap<(usize, char)>` orders by count
// then by char, no custom Ord; the held-out element is an `Option` taken with `prev.take()`. Mistakes: re-inserting the same char
// immediately; forgetting idle time when the heap is empty but the cooldown queue is not.
// ---------------------------------------------------------------------------------------------------------------------
fn least_interval(tasks: &[u8], n: usize) -> usize {
    let mut cnt = [0usize; 26];
    for &t in tasks {
        cnt[(t - b'A') as usize] += 1;
    }
    let mut heap: BinaryHeap<usize> = cnt.iter().copied().filter(|&c| c > 0).collect();
    let mut cool: VecDeque<(usize, usize)> = VecDeque::new(); // (ready_at, remaining)
    let mut time = 0;
    while !heap.is_empty() || !cool.is_empty() {
        time += 1;
        if cool.front().is_some_and(|&(t, _)| t <= time) {
            heap.push(cool.pop_front().unwrap().1);
        }
        if let Some(c) = heap.pop()
            && c > 1
        {
            cool.push_back((time + n + 1, c - 1));
        }
    }
    time
}
fn least_interval_formula(tasks: &[u8], n: usize) -> usize {
    let mut cnt = [0usize; 26];
    for &t in tasks {
        cnt[(t - b'A') as usize] += 1;
    }
    let mx = *cnt.iter().max().unwrap();
    let nmax = cnt.iter().filter(|&&c| c == mx).count();
    tasks.len().max((mx.max(1) - 1) * (n + 1) + nmax)
}
fn reorganize(s: &str) -> Option<String> {
    let mut cnt: HashMap<char, usize> = HashMap::new();
    for c in s.chars() {
        *cnt.entry(c).or_insert(0) += 1;
    }
    let mut heap: BinaryHeap<(usize, char)> = cnt.into_iter().map(|(c, n)| (n, c)).collect();
    let (mut out, mut held) = (String::new(), None::<(usize, char)>);
    while let Some((c, ch)) = heap.pop() {
        out.push(ch);
        if let Some(h) = held.take() {
            heap.push(h);
        }
        if c > 1 {
            held = Some((c - 1, ch));
        }
    }
    if out.len() == s.len() {
        Some(out)
    } else {
        None
    }
}
fn q18() {
    assert_eq!(least_interval(b"AAABBB", 2), 8);
    assert_eq!(least_interval(b"AAABBB", 0), 6);
    assert_eq!(least_interval(b"AAAAAABCDEFG", 2), 16);
    assert_eq!(reorganize("aab").map(|s| s.len()), Some(3));
    assert_eq!(reorganize("aaab"), None);
    let mut r = Rng(0x2012);
    let (mut some, mut none) = (0, 0);
    for _ in 0..2000 {
        let len = 1 + r.range(10);
        let alpha = 1 + r.range(5);
        let tasks: Vec<u8> = (0..len).map(|_| b'A' + r.range(alpha) as u8).collect();
        let n = r.range(5);
        assert_eq!(least_interval(&tasks, n), least_interval_formula(&tasks, n));
        let s = String::from_utf8(tasks.iter().map(|b| b + 32).collect()).unwrap();
        let maxf = (b'a'..=b'z')
            .map(|c| s.bytes().filter(|&b| b == c).count())
            .max()
            .unwrap();
        match reorganize(&s) {
            Some(o) => {
                some += 1;
                assert!(maxf <= len.div_ceil(2));
                assert!(o.as_bytes().windows(2).all(|w| w[0] != w[1]));
                let (mut a, mut b): (Vec<u8>, Vec<u8>) = (o.into_bytes(), s.into_bytes());
                a.sort();
                b.sort();
                assert_eq!(a, b, "same letters");
            }
            None => {
                none += 1;
                assert!(maxf > len.div_ceil(2));
            }
        }
    }
    assert!(some > 100 && none > 100);
}

// ---------------------------------------------------------------------------------------------------------------------
// Q19. Meeting rooms II: given intervals [start, end), the minimum number of rooms so no two meetings in one room overlap
// ([[0,30],[5,10],[15,20]] -> 2; [[7,10],[2,4]] -> 1). Approach: sort by start; a MIN-heap of end times of rooms in use; for each meeting,
// if the earliest end is <= start reuse that room (pop), then push this end. The heap size at the end (or its max) is the answer.
// O(n log n) time, O(n) space. Alternative: sort starts and ends separately and sweep (two pointers), or +1/-1 events. Rust wrinkle:
// `BinaryHeap<Reverse<i32>>` and `peek()` returning `Option<&Reverse<i32>>`, compared via `.0`; `sort_unstable_by_key` on tuples.
// Mistakes: `<` vs `<=` (a meeting ending at 5 and another starting at 5 may share), forgetting to sort. Follow-ups: meeting rooms I (any overlap?),
// return the assignment of meetings to rooms, car pooling / minimum platforms (same problem).
// ---------------------------------------------------------------------------------------------------------------------
fn min_rooms(iv: &[(i32, i32)]) -> usize {
    let mut v = iv.to_vec();
    v.sort_unstable();
    let mut ends: BinaryHeap<Reverse<i32>> = BinaryHeap::new();
    for (s, e) in v {
        if ends.peek().is_some_and(|&Reverse(t)| t <= s) {
            ends.pop();
        }
        ends.push(Reverse(e));
    }
    ends.len()
}
fn q19() {
    assert_eq!(min_rooms(&[(0, 30), (5, 10), (15, 20)]), 2);
    assert_eq!(min_rooms(&[(7, 10), (2, 4)]), 1);
    assert_eq!(min_rooms(&[]), 0);
    assert_eq!(
        min_rooms(&[(1, 5), (5, 9)]),
        1,
        "touching intervals share a room"
    );
    let mut r = Rng(0x2013);
    for _ in 0..2000 {
        let iv: Vec<(i32, i32)> = (0..r.range(12))
            .map(|_| {
                let s = r.int(0, 20);
                (s, s + r.int(1, 8))
            })
            .collect();
        let want = (0..30)
            .map(|t| iv.iter().filter(|&&(s, e)| s <= t && t < e).count())
            .max()
            .unwrap();
        assert_eq!(min_rooms(&iv), want);
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// Q22. Smallest range covering at least one number from each of k sorted lists: [[4,10,15,24,26],[0,9,12,20],[5,18,22,30]] -> [20,24].
// "Smaller" = smaller b-a, ties broken by smaller a. Approach: keep one pointer per list in a MIN-heap; track the current maximum of the
// pointers. The range [heap min, current max] covers all lists; record it, then advance the list that supplied the minimum (the only way
// to shrink the range from the left); stop when that list is exhausted. O(n log k) time, O(k) space. Rust wrinkle: heap of
// `Reverse<(value, list, index)>`; no struct needed because tuples compare lexicographically. Mistakes: recomputing the max each step (O(k)),
// not stopping when one list ends, ties (use strict `<` to keep the smaller start). Related: merge k sorted (Q16) is the same skeleton.
// ---------------------------------------------------------------------------------------------------------------------
fn smallest_range(lists: &[Vec<i32>]) -> (i32, i32) {
    let mut h = BinaryHeap::new();
    let mut cur_max = i32::MIN;
    for (li, l) in lists.iter().enumerate() {
        h.push(Reverse((l[0], li, 0usize)));
        cur_max = cur_max.max(l[0]);
    }
    let mut best = (h.peek().unwrap().0.0, cur_max);
    while let Some(Reverse((v, li, ix))) = h.pop() {
        if (cur_max as i64 - v as i64) < (best.1 as i64 - best.0 as i64) {
            best = (v, cur_max);
        }
        match lists[li].get(ix + 1) {
            None => break,
            Some(&nv) => {
                cur_max = cur_max.max(nv);
                h.push(Reverse((nv, li, ix + 1)));
            }
        }
    }
    best
}
fn q22() {
    let l = vec![
        vec![4, 10, 15, 24, 26],
        vec![0, 9, 12, 20],
        vec![5, 18, 22, 30],
    ];
    assert_eq!(smallest_range(&l), (20, 24));
    assert_eq!(
        smallest_range(&[vec![1, 2, 3], vec![1, 2, 3], vec![1, 2, 3]]),
        (1, 1)
    );
    let mut r = Rng(0x2016);
    for _ in 0..2000 {
        let k = 1 + r.range(4);
        let lists: Vec<Vec<i32>> = (0..k)
            .map(|_| {
                let mut v = rand_vec(&mut r, 5, -10, 10);
                v.push(r.int(-10, 10));
                v.sort();
                v
            })
            .collect();
        let vals: Vec<i32> = lists.concat();
        let mut best: Option<(i32, i32)> = None;
        for &a in &vals {
            for &b in &vals {
                if a <= b && lists.iter().all(|l| l.iter().any(|&x| a <= x && x <= b)) {
                    let better = best.is_none_or(|(ba, bb)| (b - a, a) < (bb - ba, ba));
                    if better {
                        best = Some((a, b));
                    }
                }
            }
        }
        assert_eq!(Some(smallest_range(&lists)), best);
    }
}

fn main() {
    q17();
    println!("Q17: ok");
    q18();
    println!("Q18: ok");
    q19();
    println!("Q19: ok");
    q22();
    println!("Q22: ok");
}

#[cfg(test)]
mod tests {
    use super::*;

    // every check main() runs, one test each
    #[test]
    fn q17_checks() {
        q17();
    }
    #[test]
    fn q18_checks() {
        q18();
    }
    #[test]
    fn q19_checks() {
        q19();
    }
    #[test]
    fn q22_checks() {
        q22();
    }

    // behaviour the header promises
    #[test]
    fn scheduling_on_the_classic_inputs() {
        assert_eq!(least_interval(b"AAABBB", 2), 8);
        assert_eq!(least_interval(b"AAABBB", 0), 6);
        assert_eq!(reorganize("aaab"), None);
        assert_eq!(min_rooms(&[(0, 30), (5, 10), (15, 20)]), 2);
        assert_eq!(min_rooms(&[(1, 5), (5, 8)]), 1); // half-open: one room is free again at 5
    }
}
