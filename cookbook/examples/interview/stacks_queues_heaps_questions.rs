//! RECIPE 612 (interview): build a binary heap, then use std's well: sift up and down, O(n) heapify, an indexed heap, Reverse, PeekMut.
//! LEVEL: intermediate
//! Use in: coding interviews (LeetCode heap tag) and "implement it yourself" rounds; schedulers and priority queues.   Run: cargo run --release --example stacks_queues_heaps_questions
//! COMMON USES: priority queues, Dijkstra with decrease-key, top-k, k-way merge, timers and event loops.
#![allow(dead_code)]
//! Read: https://www.techinterviewhandbook.org/grind75 , https://interviewing.io/rust-interview-questions , https://dev.to/seanchen1991/implementing-an-lru-cache-in-rust-33pp ,
//! https://rust-unofficial.github.io/too-many-lists/ , https://www.techinterview.org/post/3233460609/linked-list-interview-patterns/
//!
//! QUESTION BANK (a generator reads these lines; the stacks, queues and heaps set below shares one numbering)
//! Q23. Implement a binary heap from scratch: sift up/down, O(n) heapify, and decrease-key with an indexed heap. [Medium] [asked: common]
//! Q24. Rust: BinaryHeap is a max-heap; how do you get a min-heap, order custom structs, and handle f64 (not Ord)? [Medium] [asked: very common]
//! Q25. Rust: what are peek_mut and PeekMut::pop, and why is VecDeque (not Vec) the queue type? [Medium] [asked: common]
//!
//! THE SET: the stacks, queues and heaps questions are split by pattern, one file each. A note such as "(Q2)"
//! means that question, in whichever file holds it:
//!   stacks_parsing_questions            parsing with a stack: Q1 Q4 Q5 Q6 Q7
//!   stacks_queues_design_questions      designing stacks and queues: Q2 Q3 Q12 Q13
//!   stacks_monotonic_deque_questions    monotonic stacks and deques: Q8 Q9 Q10 Q11
//!   heaps_top_k_merge_questions         top k and k-way merge: Q14 Q15 Q16 Q20 Q21
//!   heaps_streams_scheduling_questions  medians and scheduling: Q17 Q18 Q19 Q22
//!   stacks_queues_heaps_questions       building a heap: Q23 Q24 Q25

use std::cmp::{Ordering, Reverse};
use std::collections::binary_heap::PeekMut;
use std::collections::{BTreeSet, BinaryHeap, VecDeque};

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
// Q23. Implement a binary heap. Array layout: children of i are 2i+1 and 2i+2, parent (i-1)/2. push = append then SIFT UP; pop = swap root
// with last, remove, SIFT DOWN. Both O(log n). HEAPIFY (build from an array): sift down every internal node from n/2-1 to 0: O(n), not
// O(n log n), because most nodes are near the leaves and sift only a few levels (sum of heights = O(n)). Part 2, DECREASE-KEY (Dijkstra,
// Prim, schedulers): an INDEXED heap stores item ids and a `pos[id]` table so an item can be found in O(1) and sifted up in O(log n); std's
// BinaryHeap has no decrease-key (the usual workaround is pushing duplicates and skipping stale entries, as Dijkstra does).
// Rust wrinkle: `Vec::swap` does every exchange (no temp variable, no unsafe); the generic `T: Ord` min-heap needs no clones; `pos` is
// `Vec<usize>` with `NIL` for "absent". Mistakes: wrong child index in sift down (pick the SMALLER child), not updating `pos` on EVERY swap.
// Verified against std::collections::BinaryHeap and a BTreeSet model of (key, id) pairs.
// ---------------------------------------------------------------------------------------------------------------------
struct MinHeap<T: Ord> {
    a: Vec<T>,
}
impl<T: Ord> MinHeap<T> {
    fn new() -> Self {
        MinHeap { a: Vec::new() }
    }
    fn from_vec(a: Vec<T>) -> Self {
        let mut h = MinHeap { a };
        for i in (0..h.a.len() / 2).rev() {
            h.sift_down(i);
        }
        h
    }
    fn push(&mut self, x: T) {
        self.a.push(x);
        self.sift_up(self.a.len() - 1);
    }
    fn pop(&mut self) -> Option<T> {
        if self.a.is_empty() {
            return None;
        }
        let last = self.a.len() - 1;
        self.a.swap(0, last);
        let x = self.a.pop();
        self.sift_down(0);
        x
    }
    fn peek(&self) -> Option<&T> {
        self.a.first()
    }
    fn sift_up(&mut self, mut i: usize) {
        while i > 0 {
            let p = (i - 1) / 2;
            if self.a[i] < self.a[p] {
                self.a.swap(i, p);
                i = p;
            } else {
                break;
            }
        }
    }
    fn sift_down(&mut self, mut i: usize) {
        let n = self.a.len();
        loop {
            let l = 2 * i + 1;
            if l >= n {
                break;
            }
            let m = if l + 1 < n && self.a[l + 1] < self.a[l] {
                l + 1
            } else {
                l
            };
            if self.a[m] < self.a[i] {
                self.a.swap(i, m);
                i = m;
            } else {
                break;
            }
        }
    }
}
const NIL: usize = usize::MAX;
struct IndexedHeap {
    heap: Vec<usize>, // item ids in heap order
    pos: Vec<usize>,  // id -> index in `heap`, NIL if absent
    key: Vec<i64>,
}
impl IndexedHeap {
    fn new(n: usize) -> Self {
        IndexedHeap {
            heap: vec![],
            pos: vec![NIL; n],
            key: vec![0; n],
        }
    }
    fn contains(&self, id: usize) -> bool {
        self.pos[id] != NIL
    }
    fn swap(&mut self, i: usize, j: usize) {
        self.heap.swap(i, j);
        self.pos[self.heap[i]] = i;
        self.pos[self.heap[j]] = j;
    }
    fn less(&self, i: usize, j: usize) -> bool {
        (self.key[self.heap[i]], self.heap[i]) < (self.key[self.heap[j]], self.heap[j])
    }
    fn push(&mut self, id: usize, key: i64) {
        assert!(!self.contains(id));
        self.key[id] = key;
        self.heap.push(id);
        let i = self.heap.len() - 1;
        self.pos[id] = i;
        self.up(i);
    }
    fn decrease_key(&mut self, id: usize, key: i64) {
        assert!(self.contains(id) && key <= self.key[id]);
        self.key[id] = key;
        self.up(self.pos[id]);
    }
    fn pop_min(&mut self) -> Option<(usize, i64)> {
        let id = *self.heap.first()?;
        let last = self.heap.len() - 1;
        self.swap(0, last);
        self.heap.pop();
        self.pos[id] = NIL;
        self.down(0);
        Some((id, self.key[id]))
    }
    fn up(&mut self, mut i: usize) {
        while i > 0 && self.less(i, (i - 1) / 2) {
            self.swap(i, (i - 1) / 2);
            i = (i - 1) / 2;
        }
    }
    fn down(&mut self, mut i: usize) {
        let n = self.heap.len();
        loop {
            let (l, r) = (2 * i + 1, 2 * i + 2);
            let mut m = i;
            if l < n && self.less(l, m) {
                m = l;
            }
            if r < n && self.less(r, m) {
                m = r;
            }
            if m == i {
                break;
            }
            self.swap(i, m);
            i = m;
        }
    }
}
fn q23() {
    let mut r = Rng(0x2017);
    for _ in 0..2000 {
        let v = rand_vec(&mut r, 30, -20, 20);
        let mut sorted = v.clone();
        sorted.sort();
        let mut h = MinHeap::from_vec(v.clone());
        let mut g = MinHeap::new();
        for &x in &v {
            g.push(x);
        }
        let mut std_heap: BinaryHeap<Reverse<i32>> = v.iter().copied().map(Reverse).collect();
        for &want in &sorted {
            assert_eq!(h.peek(), Some(&want));
            assert_eq!(h.pop(), Some(want));
            assert_eq!(g.pop(), Some(want));
            assert_eq!(std_heap.pop().map(|x| x.0), Some(want));
        }
        assert_eq!((h.pop(), g.pop()), (None, None));
    }
    for _ in 0..300 {
        let n = 12;
        let (mut ih, mut model): (IndexedHeap, BTreeSet<(i64, usize)>) =
            (IndexedHeap::new(n), BTreeSet::new());
        let mut keys = vec![0i64; n];
        for _ in 0..200 {
            let id = r.range(n);
            match r.range(3) {
                0 if !ih.contains(id) => {
                    let k = r.int(0, 50) as i64;
                    ih.push(id, k);
                    model.insert((k, id));
                    keys[id] = k;
                }
                1 if ih.contains(id) => {
                    let k = keys[id] - r.int(0, 10) as i64;
                    ih.decrease_key(id, k);
                    model.remove(&(keys[id], id));
                    model.insert((k, id));
                    keys[id] = k;
                }
                _ => {
                    let want = model.pop_first().map(|(k, i)| (i, k));
                    assert_eq!(ih.pop_min(), want);
                }
            }
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// Q24. Rust wrinkles of BinaryHeap (all three come up in interviews):
//  (1) It is a MAX-heap. For a min-heap wrap items in `std::cmp::Reverse` (`Reverse(3) < Reverse(2)`), read with `.0`; tuples inside Reverse
//      keep lexicographic order, so `Reverse((dist, node))` is the Dijkstra queue.
//  (2) Custom ordering: implement `Ord` (and `PartialOrd` by delegating to it, plus Eq/PartialEq consistent with it). Reverse the comparison
//      to turn a max-heap into a min-heap for that struct; break ties with a field so the order is total and deterministic.
//  (3) `f64` is NOT `Ord` (NaN breaks totality: `f64::NAN.partial_cmp(&1.0)` is None), so `BinaryHeap<f64>` does not compile. Use a wrapper
//      that orders by `f64::total_cmp` (IEEE total order: -NaN < -inf < ... < -0.0 < +0.0 < ... < +inf < +NaN), or keep integers/scaled values.
// An inconsistent Ord does not cause unsafety, but the heap order becomes unspecified: bugs, not UB. Interviewer is testing: do you know
// why the compiler refuses `BinaryHeap<f64>` and the fix. Mistakes: `partial_cmp(..).unwrap()` in a comparator (panics on NaN).
// ---------------------------------------------------------------------------------------------------------------------
#[derive(Debug, PartialEq, Eq)]
struct Task {
    priority: u32,
    name: String,
}
impl Ord for Task {
    fn cmp(&self, o: &Self) -> Ordering {
        self.priority
            .cmp(&o.priority)
            .then_with(|| o.name.cmp(&self.name)) // higher priority first; ties: alphabetical first
    }
}
impl PartialOrd for Task {
    fn partial_cmp(&self, o: &Self) -> Option<Ordering> {
        Some(self.cmp(o))
    }
}
#[derive(Debug, Clone, Copy)]
struct OrdF64(f64);
impl PartialEq for OrdF64 {
    fn eq(&self, o: &Self) -> bool {
        self.0.total_cmp(&o.0) == Ordering::Equal
    }
}
impl Eq for OrdF64 {}
impl Ord for OrdF64 {
    fn cmp(&self, o: &Self) -> Ordering {
        self.0.total_cmp(&o.0)
    }
}
impl PartialOrd for OrdF64 {
    fn partial_cmp(&self, o: &Self) -> Option<Ordering> {
        Some(self.cmp(o))
    }
}
fn q24() {
    // (1) max-heap and Reverse
    let mut h: BinaryHeap<i32> = [3, 1, 4, 1, 5].into_iter().collect();
    assert_eq!(h.pop(), Some(5));
    let mut m: BinaryHeap<Reverse<i32>> = [3, 1, 4, 1, 5].into_iter().map(Reverse).collect();
    assert_eq!(m.pop(), Some(Reverse(1)));
    assert!(Reverse(3) < Reverse(2));
    // (2) custom Ord
    let mut tasks: BinaryHeap<Task> = BinaryHeap::new();
    let mut r = Rng(0x2018);
    let mut model = vec![];
    for i in 0..200 {
        let t = Task {
            priority: r.range(5) as u32,
            name: format!("t{:03}", r.range(300) + i),
        };
        model.push((t.priority, t.name.clone()));
        tasks.push(t);
    }
    model.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    let popped: Vec<(u32, String)> = std::iter::from_fn(|| tasks.pop())
        .map(|t| (t.priority, t.name))
        .collect();
    assert_eq!(popped, model);
    // (3) f64
    assert_eq!(
        f64::NAN.partial_cmp(&1.0),
        None,
        "NaN is unordered: f64 cannot be Ord"
    );
    let mut fh: BinaryHeap<OrdF64> = BinaryHeap::new();
    let vals = [2.5, -1.0, f64::INFINITY, 0.0, -0.0, f64::NAN, 1e-9, -3.25];
    for v in vals {
        fh.push(OrdF64(v));
    }
    let mut want: Vec<f64> = vals.to_vec();
    want.sort_by(|a, b| b.total_cmp(a));
    let got: Vec<f64> = std::iter::from_fn(|| fh.pop()).map(|x| x.0).collect();
    assert!(got[0].is_nan() && got[1] == f64::INFINITY);
    assert_eq!(
        got.iter().map(|x| x.to_bits()).collect::<Vec<_>>(),
        want.iter().map(|x| x.to_bits()).collect::<Vec<_>>()
    );
    let mut plain = vec![2.5, -1.0, 0.5];
    plain.sort_by(f64::total_cmp); // Vec<f64> sorts fine with a comparator even though f64 is not Ord
    assert_eq!(plain, vec![-1.0, 0.5, 2.5]);
}

// ---------------------------------------------------------------------------------------------------------------------
// Q25. (a) `BinaryHeap::peek_mut()` returns `Option<PeekMut>`, a guard giving `&mut` to the top element; when the guard DROPS the heap sifts
// the (possibly changed) top down. That makes "replace the top" one O(log k) operation instead of pop + push (two). `PeekMut::pop(guard)`
// removes the top through the guard (e.g. pop while a condition holds). Typical use: keep the k smallest items: a MAX-heap of size k whose top
// is the worst of the best; a new item smaller than the top overwrites it through peek_mut. (b) Queue type: `Vec::remove(0)` shifts every
// element (O(n)) so a Vec used as a queue makes BFS O(n^2); `VecDeque` is a ring buffer with O(1) push/pop at both ends and indexing. Cost:
// storage may wrap, so it is not one contiguous slice (use `make_contiguous` or `as_slices`). Mistakes: holding the PeekMut guard while
// touching the heap again (borrow error, by design); expecting the change to be visible in heap order before the guard drops.
// ---------------------------------------------------------------------------------------------------------------------
fn k_smallest(v: &[i32], k: usize) -> Vec<i32> {
    let mut h: BinaryHeap<i32> = BinaryHeap::with_capacity(k);
    for &x in v {
        if h.len() < k {
            h.push(x);
        } else if let Some(mut top) = h.peek_mut()
            && x < *top
        {
            *top = x; // one sift-down when the guard drops, instead of pop + push
        }
    }
    h.into_sorted_vec()
}
fn q25() {
    let mut r = Rng(0x2019);
    for _ in 0..2000 {
        let v = rand_vec(&mut r, 25, -10, 10);
        let k = r.range(8);
        let mut s = v.clone();
        s.sort();
        s.truncate(k);
        assert_eq!(k_smallest(&v, k), s);
    }
    let mut h: BinaryHeap<i32> = (1..=10).collect();
    while let Some(top) = h.peek_mut() {
        if *top > 6 {
            PeekMut::pop(top); // remove the top through the guard
        } else {
            break;
        }
    }
    assert_eq!(h.into_sorted_vec(), vec![1, 2, 3, 4, 5, 6]);
    // VecDeque vs Vec as a queue: identical behaviour, very different cost (remove(0) shifts everything)
    let (mut dq, mut v): (VecDeque<u32>, Vec<u32>) = (VecDeque::new(), Vec::new());
    let mut shifted = 0usize;
    for i in 0..3000u32 {
        dq.push_back(i);
        v.push(i);
        if i % 3 == 0 {
            shifted += v.len() - 1; // elements moved by remove(0)
            assert_eq!(dq.pop_front(), Some(v.remove(0)));
        }
    }
    assert!(dq.iter().eq(v.iter()));
    assert!(
        shifted > 500_000,
        "Vec::remove(0) moved {shifted} elements; pop_front moved none"
    );
    let (a, b) = dq.as_slices();
    assert_eq!(a.len() + b.len(), dq.len());
}

fn main() {
    q23();
    println!("Q23: ok");
    q24();
    println!("Q24: ok");
    q25();
    println!("Q25: ok");
}

#[cfg(test)]
mod tests {
    use super::*;

    // every check main() runs, one test each
    #[test]
    fn q23_checks() {
        q23();
    }
    #[test]
    fn q24_checks() {
        q24();
    }
    #[test]
    fn q25_checks() {
        q25();
    }

    // behaviour the header promises
    #[test]
    fn heapify_then_pop_gives_sorted_order() {
        let mut h = MinHeap::from_vec(vec![5, 3, 8, 1, 9, 2]);
        let mut out = Vec::new();
        while let Some(x) = h.pop() {
            out.push(x);
        }
        assert_eq!(out, vec![1, 2, 3, 5, 8, 9]);
    }
}
