//! RECIPE 4724 (interview): heaps for top k and merging: kth largest, top k frequent, merge k sorted arrays, k closest points, connect ropes.
//! LEVEL: intermediate
//! Use in: coding interviews (LeetCode heap tag); keeping the best k of a stream, and merging sorted inputs.   Run: cargo run --release --example heaps_top_k_merge_questions
//! COMMON USES: top-k dashboards, k-way merge (external sort, LSM compaction), nearest-neighbour shortlists, Huffman coding.
#![allow(dead_code)]
//! Read: https://www.techinterviewhandbook.org/grind75 , https://interviewing.io/rust-interview-questions , https://dev.to/seanchen1991/implementing-an-lru-cache-in-rust-33pp ,
//! https://rust-unofficial.github.io/too-many-lists/ , https://www.techinterview.org/post/3233460609/linked-list-interview-patterns/
//! See also: examples/interview/linked_lists_in_rust.rs (merge k lists on Box lists).
//!
//! QUESTION BANK (a generator reads these lines; the stacks, queues and heaps set below shares one numbering)
//! Q14. Kth largest element: min-heap of size k versus quickselect. [Medium] [asked: very common]
//! Q15. Top k frequent elements: heap and bucket sort. [Medium] [asked: very common]
//! Q16. Merge k sorted arrays: heap with Reverse, divide and conquer, and counting comparisons. [Hard] [asked: very common]
//! Q20. K closest points to the origin. [Medium] [asked: very common]
//! Q21. Connect ropes with minimum total cost (Huffman-like merging). [Medium] [asked: common]
//!
//! THE SET: the stacks, queues and heaps questions are split by pattern, one file each. A note such as "(Q2)"
//! means that question, in whichever file holds it:
//!   stacks_parsing_questions            parsing with a stack: Q1 Q4 Q5 Q6 Q7
//!   stacks_queues_design_questions      designing stacks and queues: Q2 Q3 Q12 Q13
//!   stacks_monotonic_deque_questions    monotonic stacks and deques: Q8 Q9 Q10 Q11
//!   heaps_top_k_merge_questions         top k and k-way merge: Q14 Q15 Q16 Q20 Q21
//!   heaps_streams_scheduling_questions  medians and scheduling: Q17 Q18 Q19 Q22
//!   stacks_queues_heaps_questions       building a heap: Q23 Q24 Q25

use std::cell::Cell;
use std::cmp::{Ordering, Reverse};
use std::collections::{BTreeSet, BinaryHeap, HashMap};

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
// Q14. Kth LARGEST element of an unsorted array (not the kth distinct): [3,2,1,5,6,4], k=2 -> 5. Approaches: sort O(n log n); MIN-heap of
// size k: push each element, pop when the size exceeds k, the top is the answer: O(n log k) time, O(k) space, works on streams;
// QUICKSELECT: partition around a random pivot and recurse only into the side holding the target: O(n) average, O(n^2) worst, O(1) extra
// space, mutates the input. Use a 3-WAY partition (<, ==, >) so many duplicates do not degrade it. Rust wrinkle: `BinaryHeap` is a MAX-heap,
// so a min-heap is `BinaryHeap<Reverse<T>>`; `v.swap` and index ranges replace pointer juggling; the RNG pivot is seeded for determinism.
// Mistakes: 0- vs 1-based k, Lomuto partition with duplicates (quadratic), a max-heap of size n. Follow-ups: median of medians (worst-case O(n)).
// ---------------------------------------------------------------------------------------------------------------------
fn kth_largest_heap(nums: &[i32], k: usize) -> Option<i32> {
    let mut h = BinaryHeap::with_capacity(k + 1);
    for &x in nums {
        h.push(Reverse(x));
        if h.len() > k {
            h.pop();
        }
    }
    if h.len() == k {
        h.peek().map(|r| r.0)
    } else {
        None
    }
}
fn quickselect(v: &mut [i32], k: usize, rng: &mut Rng) -> i32 {
    let (mut lo, mut hi) = (0usize, v.len() - 1); // find the k-th smallest, 0-indexed
    loop {
        if lo == hi {
            return v[lo];
        }
        let pivot = v[lo + rng.range(hi - lo + 1)];
        let (mut lt, mut i, mut gt) = (lo, lo, hi + 1);
        while i < gt {
            match v[i].cmp(&pivot) {
                Ordering::Less => {
                    v.swap(lt, i);
                    lt += 1;
                    i += 1;
                }
                Ordering::Greater => {
                    gt -= 1;
                    v.swap(i, gt);
                }
                Ordering::Equal => i += 1,
            }
        }
        // now [lo,lt) < pivot, [lt,gt) == pivot, [gt,hi] > pivot
        if k < lt {
            hi = lt - 1;
        } else if k >= gt {
            lo = gt;
        } else {
            return pivot;
        }
    }
}
fn q14() {
    assert_eq!(kth_largest_heap(&[3, 2, 1, 5, 6, 4], 2), Some(5));
    assert_eq!(kth_largest_heap(&[3, 2, 3, 1, 2, 4, 5, 5, 6], 4), Some(4));
    assert_eq!(kth_largest_heap(&[1], 2), None);
    let mut rng = Rng(0x2F);
    let mut r = Rng(0x200E);
    for _ in 0..2000 {
        let v = rand_vec(&mut r, 25, -6, 6);
        if v.is_empty() {
            continue;
        }
        let k = 1 + r.range(v.len());
        let mut sorted = v.clone();
        sorted.sort_unstable_by(|a, b| b.cmp(a));
        assert_eq!(kth_largest_heap(&v, k), Some(sorted[k - 1]));
        let mut w = v.clone();
        assert_eq!(quickselect(&mut w, v.len() - k, &mut rng), sorted[k - 1]);
    }
    let mut same = vec![7; 100_000]; // all equal: 3-way partition finishes in one pass
    assert_eq!(quickselect(&mut same, 500, &mut rng), 7);
}

// ---------------------------------------------------------------------------------------------------------------------
// Q15. Top k frequent elements: [1,1,1,2,2,3], k=2 -> [1,2] (any order). Better than O(n log n). Approaches: (1) count with a HashMap, keep a
// MIN-heap of (count, value) of size k: O(n log k). (2) BUCKET SORT by frequency: bucket[f] = values appearing f times (f <= n), scan from
// high to low: O(n) time and space. Rust wrinkle: `*map.entry(x).or_insert(0) += 1` counting idiom; the heap holds `Reverse((count, x))` so
// the smallest count is evicted; tuples order lexicographically, which also makes ties deterministic. Mistakes: sorting the whole map,
// buckets of size n instead of n+1. Follow-ups: streaming top-k (count-min sketch), top k frequent words (ties by lexicographic order).
// ---------------------------------------------------------------------------------------------------------------------
fn count_map(nums: &[i32]) -> HashMap<i32, usize> {
    let mut m = HashMap::new();
    for &x in nums {
        *m.entry(x).or_insert(0) += 1;
    }
    m
}
fn top_k_heap(nums: &[i32], k: usize) -> Vec<i32> {
    let mut h = BinaryHeap::new();
    for (x, c) in count_map(nums) {
        h.push(Reverse((c, x)));
        if h.len() > k {
            h.pop();
        }
    }
    h.into_iter().map(|Reverse((_, x))| x).collect()
}
fn top_k_bucket(nums: &[i32], k: usize) -> Vec<i32> {
    let mut buckets: Vec<Vec<i32>> = vec![vec![]; nums.len() + 1];
    for (x, c) in count_map(nums) {
        buckets[c].push(x);
    }
    buckets.into_iter().rev().flatten().take(k).collect()
}
fn q15() {
    for f in [top_k_heap, top_k_bucket] {
        let mut got = f(&[1, 1, 1, 2, 2, 3], 2);
        got.sort();
        assert_eq!(got, vec![1, 2]);
        assert_eq!(f(&[1], 1), vec![1]);
    }
    let mut r = Rng(0x200F);
    for _ in 0..2000 {
        let v = rand_vec(&mut r, 30, -5, 5);
        let cm = count_map(&v);
        if cm.is_empty() {
            continue;
        }
        let k = 1 + r.range(cm.len());
        let mut want: Vec<usize> = cm.values().copied().collect();
        want.sort_unstable_by(|a, b| b.cmp(a));
        want.truncate(k);
        for f in [top_k_heap, top_k_bucket] {
            let got = f(&v, k);
            let mut freqs: Vec<usize> = got.iter().map(|x| cm[x]).collect();
            freqs.sort_unstable_by(|a, b| b.cmp(a));
            assert_eq!(
                freqs, want,
                "ties may differ, but the frequencies of the answer must be the top-k frequencies"
            );
            assert_eq!(
                got.iter().collect::<BTreeSet<_>>().len(),
                k,
                "distinct elements"
            );
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// Q16. MERGE K SORTED ARRAYS (the same question as "merge k sorted lists", see linked_lists_in_rust.rs Q5). n = total elements, k lists.
// (1) Merge one list into an accumulator, k times: O(n*k) comparisons. (2) HEAP of the k current heads, `Reverse` makes it a min-heap:
// O(n log k) time, O(k) space, and it STREAMS (works on iterators, files, external sort). (3) DIVIDE AND CONQUER: merge lists pairwise in
// rounds, ceil(log2 k) rounds each touching n elements: O(n log k) time, no heap, simple. (4) A TOURNAMENT / LOSER TREE keeps the k heads in a
// binary tournament so a replacement costs ONE root-to-leaf path of log2 k comparisons, not the ~2 log k of a heap sift-down: the structure
// used by real external sorters and Knuth's replacement selection (described only; the heap is what interviewers expect).
// We COUNT comparisons by wrapping the key in a type whose `Ord` increments a thread-local counter, and assert the bounds: D&C uses at most
// n*ceil(log2 k), and for many lists the one-by-one merge uses clearly more. Rust wrinkle: the heap element is `Reverse<(T, list, idx)>`: tuples
// compare lexicographically, indices break ties deterministically, and NO node pointers are needed (compare Q5 in the linked-list recipe).
// Mistakes: pushing the whole input into the heap (O(n) space); forgetting to push the next element of the list just popped; empty lists.
// ---------------------------------------------------------------------------------------------------------------------
thread_local! { static CMP: Cell<u64> = const { Cell::new(0) }; }
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct Counted(i32);
impl Ord for Counted {
    fn cmp(&self, o: &Self) -> Ordering {
        CMP.with(|c| c.set(c.get() + 1));
        self.0.cmp(&o.0)
    }
}
impl PartialOrd for Counted {
    fn partial_cmp(&self, o: &Self) -> Option<Ordering> {
        Some(self.cmp(o))
    }
}
fn merge_two<T: Ord + Copy>(a: &[T], b: &[T]) -> Vec<T> {
    let (mut i, mut j) = (0, 0);
    let mut out = Vec::with_capacity(a.len() + b.len());
    while i < a.len() && j < b.len() {
        if a[i] <= b[j] {
            out.push(a[i]);
            i += 1;
        } else {
            out.push(b[j]);
            j += 1;
        }
    }
    out.extend_from_slice(&a[i..]);
    out.extend_from_slice(&b[j..]);
    out
}
fn merge_one_by_one<T: Ord + Copy>(lists: &[Vec<T>]) -> Vec<T> {
    lists.iter().fold(Vec::new(), |acc, l| merge_two(&acc, l))
}
fn merge_dc<T: Ord + Copy>(lists: &[Vec<T>]) -> Vec<T> {
    let mut cur: Vec<Vec<T>> = lists.to_vec();
    if cur.is_empty() {
        return vec![];
    }
    while cur.len() > 1 {
        cur = cur
            .chunks(2)
            .map(|c| {
                if c.len() == 2 {
                    merge_two(&c[0], &c[1])
                } else {
                    c[0].clone()
                }
            })
            .collect();
    }
    cur.pop().unwrap()
}
fn merge_heap<T: Ord + Copy>(lists: &[Vec<T>]) -> Vec<T> {
    let mut h = BinaryHeap::new();
    for (li, l) in lists.iter().enumerate() {
        if let Some(&x) = l.first() {
            h.push(Reverse((x, li, 0usize)));
        }
    }
    let mut out = Vec::new();
    while let Some(Reverse((x, li, ix))) = h.pop() {
        out.push(x);
        if let Some(&nx) = lists[li].get(ix + 1) {
            h.push(Reverse((nx, li, ix + 1)));
        }
    }
    out
}
fn count_cmps<R>(f: impl FnOnce() -> R) -> (R, u64) {
    CMP.with(|c| c.set(0));
    let r = f();
    (r, CMP.with(|c| c.get()))
}
fn q16() {
    let mut r = Rng(0x2010);
    for round in 0..2000 {
        let k = if round % 10 == 0 {
            16 + r.range(48)
        } else {
            r.range(9)
        };
        let lists: Vec<Vec<Counted>> = (0..k)
            .map(|_| {
                let mut v = rand_vec(&mut r, if k >= 16 { 40 } else { 8 }, -50, 50);
                v.sort();
                v.into_iter().map(Counted).collect()
            })
            .collect();
        let mut want: Vec<Counted> = lists.concat();
        want.sort();
        let ((a, ca), (b, cb), (c, cc)) = (
            count_cmps(|| merge_one_by_one(&lists)),
            count_cmps(|| merge_dc(&lists)),
            count_cmps(|| merge_heap(&lists)),
        );
        assert_eq!((&a, &b, &c), (&want, &want, &want));
        let n = want.len() as u64;
        let rounds = if k <= 1 {
            0
        } else {
            (usize::BITS - (k - 1).leading_zeros()) as u64
        };
        assert!(
            cb <= n * rounds.max(1),
            "divide and conquer: at most n*ceil(log2 k) comparisons ({cb} vs n={n}, rounds={rounds})"
        );
        assert!(
            cc <= 3 * n * (rounds + 1) + k as u64 * 2,
            "heap: O(n log k)"
        );
        if k >= 32 && n > 400 {
            assert!(
                ca > cb && ca > cc,
                "one-by-one merging does Theta(n*k) work: {ca} vs {cb}/{cc}"
            );
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// Q20. K closest points to the origin: [[1,3],[-2,2]], k=1 -> [[-2,2]]. Approaches: sort by distance O(n log n); MAX-heap of size k keyed by
// distance (pop the farthest when the size exceeds k): O(n log k), O(k) space; quickselect O(n) average. Compare SQUARED distances (no sqrt,
// no floating-point error): use i64 because (x*x + y*y) overflows i32 near 1e5. Rust wrinkle: the heap stores `(i64, usize)` (distance,
// index) so tuples order for free and we avoid cloning points; had we used f64 distances we could not put them in a heap (f64 is not Ord, see Q24).
// Mistakes: min-heap of everything (O(n log n)), sqrt rounding ties, i32 overflow. Follow-up: k closest to an arbitrary point; streaming.
// ---------------------------------------------------------------------------------------------------------------------
fn k_closest(points: &[(i32, i32)], k: usize) -> Vec<(i32, i32)> {
    let d = |p: (i32, i32)| (p.0 as i64).pow(2) + (p.1 as i64).pow(2);
    let mut h: BinaryHeap<(i64, usize)> = BinaryHeap::new();
    for (i, &p) in points.iter().enumerate() {
        h.push((d(p), i));
        if h.len() > k {
            h.pop();
        }
    }
    h.into_iter().map(|(_, i)| points[i]).collect()
}
fn q20() {
    assert_eq!(k_closest(&[(1, 3), (-2, 2)], 1), vec![(-2, 2)]);
    assert_eq!(k_closest(&[(100_000, 100_000), (0, 1)], 1), vec![(0, 1)]);
    let mut r = Rng(0x2014);
    for _ in 0..2000 {
        let pts: Vec<(i32, i32)> = (0..r.range(15))
            .map(|_| (r.int(-6, 6), r.int(-6, 6)))
            .collect();
        let k = r.range(pts.len() + 1);
        let d = |p: &(i32, i32)| (p.0 * p.0 + p.1 * p.1) as i64;
        let mut want: Vec<i64> = pts.iter().map(d).collect();
        want.sort();
        want.truncate(k);
        let mut got: Vec<i64> = k_closest(&pts, k).iter().map(d).collect();
        got.sort();
        assert_eq!(got, want);
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// Q21. Connect ropes: lengths [4,3,2,6]; joining two ropes costs the sum of their lengths; minimise the total cost to get one rope (= 29).
// Greedy (Huffman coding): always join the two SHORTEST ropes, since every merge cost is paid again by every later merge containing it, so
// small ropes should be merged early (deep in the merge tree). Min-heap: pop two, push the sum, add the sum to the cost. O(n log n).
// Proof sketch: exchange argument; the optimal merge tree is Huffman's tree. Rust wrinkle: `BinaryHeap<Reverse<u64>>` from `into_iter().map(Reverse).collect()`
// (O(n) heapify); `while h.len() > 1`, then two `pop().unwrap()`. Mistakes: max-heap, forgetting that sums go BACK into the heap, u32 overflow.
// Verified against an exhaustive search over every merge order for up to 6 ropes. Follow-ups: Huffman codes themselves; k-ary merge.
// ---------------------------------------------------------------------------------------------------------------------
fn min_cost_connect(ropes: &[u64]) -> u64 {
    let mut h: BinaryHeap<Reverse<u64>> = ropes.iter().copied().map(Reverse).collect();
    let mut cost = 0;
    while h.len() > 1 {
        let (Reverse(a), Reverse(b)) = (h.pop().unwrap(), h.pop().unwrap());
        cost += a + b;
        h.push(Reverse(a + b));
    }
    cost
}
fn min_cost_brute(ropes: Vec<u64>) -> u64 {
    if ropes.len() <= 1 {
        return 0;
    }
    let mut best = u64::MAX;
    for i in 0..ropes.len() {
        for j in i + 1..ropes.len() {
            let mut rest: Vec<u64> = ropes
                .iter()
                .enumerate()
                .filter(|&(k, _)| k != i && k != j)
                .map(|(_, &x)| x)
                .collect();
            let s = ropes[i] + ropes[j];
            rest.push(s);
            best = best.min(s + min_cost_brute(rest));
        }
    }
    best
}
fn q21() {
    assert_eq!(min_cost_connect(&[4, 3, 2, 6]), 29);
    assert_eq!(min_cost_connect(&[5]), 0);
    assert_eq!(min_cost_connect(&[]), 0);
    let mut r = Rng(0x2015);
    for _ in 0..2000 {
        let v: Vec<u64> = (0..r.range(7)).map(|_| 1 + r.range(9) as u64).collect();
        assert_eq!(min_cost_connect(&v), min_cost_brute(v.clone()));
    }
}

fn main() {
    q14();
    println!("Q14: ok");
    q15();
    println!("Q15: ok");
    q16();
    println!("Q16: ok");
    q20();
    println!("Q20: ok");
    q21();
    println!("Q21: ok");
}

#[cfg(test)]
mod tests {
    use super::*;

    // every check main() runs, one test each
    #[test]
    fn q14_checks() {
        q14();
    }
    #[test]
    fn q15_checks() {
        q15();
    }
    #[test]
    fn q16_checks() {
        q16();
    }
    #[test]
    fn q20_checks() {
        q20();
    }
    #[test]
    fn q21_checks() {
        q21();
    }

    // behaviour the header promises
    #[test]
    fn heaps_on_the_classic_inputs() {
        assert_eq!(kth_largest_heap(&[3, 2, 1, 5, 6, 4], 2), Some(5));
        assert_eq!(kth_largest_heap(&[1], 2), None);
        assert_eq!(min_cost_connect(&[4, 3, 2, 6]), 29);
        let lists = [vec![1, 4, 5], vec![1, 3, 4], vec![2, 6]];
        assert_eq!(merge_heap(&lists), vec![1, 1, 2, 3, 4, 4, 5, 6]);
    }
}
