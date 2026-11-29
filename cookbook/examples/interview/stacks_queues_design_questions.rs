//! RECIPE 4722 (interview): design questions: a min/max stack, a queue from two stacks (and back), a ring buffer, a naive LRU cache.
//! LEVEL: intermediate
//! Use in: coding interviews (LeetCode design tag); building a container with an extra O(1) operation and explaining its cost.   Run: cargo run --release --example stacks_queues_design_questions
//! COMMON USES: undo stacks, message queues, fixed-size buffers for audio and logs, caches.
#![allow(dead_code)]
//! Read: https://www.techinterviewhandbook.org/grind75 , https://interviewing.io/rust-interview-questions , https://dev.to/seanchen1991/implementing-an-lru-cache-in-rust-33pp ,
//! https://rust-unofficial.github.io/too-many-lists/ , https://www.techinterview.org/post/3233460609/linked-list-interview-patterns/
//! See also: examples/data_structures/lru_cache.rs (the O(1) LRU).
//!
//! QUESTION BANK (a generator reads these lines; the stacks, queues and heaps set below shares one numbering)
//! Q2. Design a stack that returns its minimum (and maximum) in O(1). [Medium] [asked: very common]
//! Q3. Implement a queue using two stacks, and a stack using two queues. [Easy] [asked: very common]
//! Q12. Design a circular queue (ring buffer) with fixed capacity. [Medium] [asked: common]
//! Q13. Implement an LRU cache the naive way with a VecDeque (the O(n) baseline) and say why it is naive. [Medium] [asked: common]
//!
//! THE SET: the stacks, queues and heaps questions are split by pattern, one file each. A note such as "(Q2)"
//! means that question, in whichever file holds it:
//!   stacks_parsing_questions            parsing with a stack: Q1 Q4 Q5 Q6 Q7
//!   stacks_queues_design_questions      designing stacks and queues: Q2 Q3 Q12 Q13
//!   stacks_monotonic_deque_questions    monotonic stacks and deques: Q8 Q9 Q10 Q11
//!   heaps_top_k_merge_questions         top k and k-way merge: Q14 Q15 Q16 Q20 Q21
//!   heaps_streams_scheduling_questions  medians and scheduling: Q17 Q18 Q19 Q22
//!   stacks_queues_heaps_questions       building a heap: Q23 Q24 Q25

use std::collections::{HashMap, VecDeque};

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

// ---------------------------------------------------------------------------------------------------------------------
// Q2. MinStack: push, pop, top, get_min in O(1) each (and a MaxStack the same way). Approach: store with each element the min/max OF THE STACK
// BELOW AND INCLUDING IT, i.e. `(value, min, max)`; the answers are always on top. O(1) time, O(n) space. Alternative: a second stack
// that only records new minimums (push on <=, pop when equal; the `<=` matters for duplicates). Rust wrinkle: `Vec<(i32,i32,i32)>` and
// `last()` return references, so `get_min` is `Option<i32>` via `map(|t| t.1)`; nothing needs `Rc`.
// Mistakes: popping the min stack on `<` for duplicates; tracking a single global min that is wrong after pop. Follow-up: max-frequency stack.
// ---------------------------------------------------------------------------------------------------------------------
struct MinMaxStack {
    items: Vec<(i32, i32, i32)>, // (value, min so far, max so far)
}
impl MinMaxStack {
    fn new() -> Self {
        MinMaxStack { items: Vec::new() }
    }
    fn push(&mut self, v: i32) {
        let (mn, mx) = self
            .items
            .last()
            .map_or((v, v), |&(_, a, b)| (a.min(v), b.max(v)));
        self.items.push((v, mn, mx));
    }
    fn pop(&mut self) -> Option<i32> {
        self.items.pop().map(|t| t.0)
    }
    fn top(&self) -> Option<i32> {
        self.items.last().map(|t| t.0)
    }
    fn min(&self) -> Option<i32> {
        self.items.last().map(|t| t.1)
    }
    fn max(&self) -> Option<i32> {
        self.items.last().map(|t| t.2)
    }
}
fn q2() {
    let mut r = Rng(0x2002);
    let (mut s, mut model) = (MinMaxStack::new(), Vec::<i32>::new());
    for _ in 0..20000 {
        if r.range(5) < 3 {
            let v = r.int(-5, 5); // many duplicates on purpose
            s.push(v);
            model.push(v);
        } else {
            assert_eq!(s.pop(), model.pop());
        }
        assert_eq!(s.top(), model.last().copied());
        assert_eq!(s.min(), model.iter().min().copied());
        assert_eq!(s.max(), model.iter().max().copied());
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// Q3. (a) Queue with two stacks: push onto `inp`; to pop/peek, if `out` is empty move EVERYTHING from `inp` to `out` (reversing order).
// Each element moves at most once, so operations are O(1) AMORTISED (a single pop can cost O(n)). (b) Stack with two queues: make push
// O(n) (enqueue to the empty queue, then drain the old queue behind it) so pop is O(1); a single queue with n-1 rotations also works.
// Rust wrinkle: peek on the queue needs `&mut self` (it may shuffle elements), a classic API surprise; returning `Option<&T>` ties the
// reference to that mutable borrow. `VecDeque` provides `pop_front` O(1). Mistakes: moving elements on every pop (O(n) each);
// moving while `out` is non-empty (breaks order). Follow-ups: amortised vs worst-case; implement with a linked list; thread-safe version.
// ---------------------------------------------------------------------------------------------------------------------
struct QueueTwoStacks<T> {
    inp: Vec<T>,
    out: Vec<T>,
}
impl<T> QueueTwoStacks<T> {
    fn new() -> Self {
        QueueTwoStacks {
            inp: vec![],
            out: vec![],
        }
    }
    fn push(&mut self, x: T) {
        self.inp.push(x);
    }
    fn shuffle(&mut self) {
        if self.out.is_empty() {
            while let Some(x) = self.inp.pop() {
                self.out.push(x);
            }
        }
    }
    fn pop(&mut self) -> Option<T> {
        self.shuffle();
        self.out.pop()
    }
    fn peek(&mut self) -> Option<&T> {
        self.shuffle();
        self.out.last()
    }
    fn len(&self) -> usize {
        self.inp.len() + self.out.len()
    }
}
struct StackTwoQueues<T> {
    q: VecDeque<T>,
    aux: VecDeque<T>,
}
impl<T> StackTwoQueues<T> {
    fn new() -> Self {
        StackTwoQueues {
            q: VecDeque::new(),
            aux: VecDeque::new(),
        }
    }
    fn push(&mut self, x: T) {
        self.aux.push_back(x);
        while let Some(y) = self.q.pop_front() {
            self.aux.push_back(y);
        }
        std::mem::swap(&mut self.q, &mut self.aux);
    }
    fn pop(&mut self) -> Option<T> {
        self.q.pop_front()
    }
    fn top(&self) -> Option<&T> {
        self.q.front()
    }
}
fn q3() {
    let mut r = Rng(0x2003);
    let (mut qs, mut model) = (QueueTwoStacks::new(), VecDeque::new());
    let (mut ss, mut smodel) = (StackTwoQueues::new(), Vec::new());
    for i in 0..20000 {
        match r.range(3) {
            0 | 1 => {
                qs.push(i);
                model.push_back(i);
                ss.push(i);
                smodel.push(i);
            }
            _ => {
                assert_eq!(qs.pop(), model.pop_front());
                assert_eq!(ss.pop(), smodel.pop());
            }
        }
        assert_eq!(qs.peek().copied(), model.front().copied());
        assert_eq!(ss.top(), smodel.last());
        assert_eq!(qs.len(), model.len());
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// Q12. Design a circular queue (ring buffer) of fixed capacity k: enqueue, dequeue, front, rear, is_empty, is_full, all O(1), no shifting.
// Approach: a buffer of k slots, a `head` index and a `len`; the write slot is (head + len) % k. Using `len` (not head/tail only) removes the
// classic "full vs empty look the same" ambiguity. Rust wrinkle: `Vec<Option<T>>` lets us `take()` an element out WITHOUT `Default` or
// `unsafe` (a `[MaybeUninit<T>]` is the zero-overhead version); enqueue on a full buffer returns `Err(x)` so the caller gets the value back
// instead of losing it. Mistakes: modulo of a negative index, off-by-one on full, shifting the array on dequeue (O(n)).
// Follow-ups: overwrite-oldest mode (log buffers, below), power-of-two capacity with a bit mask, lock-free SPSC version with atomics.
// ---------------------------------------------------------------------------------------------------------------------
struct Ring<T> {
    buf: Vec<Option<T>>,
    head: usize,
    len: usize,
}
impl<T> Ring<T> {
    fn new(k: usize) -> Self {
        assert!(k > 0);
        Ring {
            buf: (0..k).map(|_| None).collect(),
            head: 0,
            len: 0,
        }
    }
    fn is_full(&self) -> bool {
        self.len == self.buf.len()
    }
    fn is_empty(&self) -> bool {
        self.len == 0
    }
    fn enqueue(&mut self, x: T) -> Result<(), T> {
        if self.is_full() {
            return Err(x);
        }
        let slot = (self.head + self.len) % self.buf.len();
        self.buf[slot] = Some(x);
        self.len += 1;
        Ok(())
    }
    fn dequeue(&mut self) -> Option<T> {
        let x = self.buf[self.head].take()?;
        self.head = (self.head + 1) % self.buf.len();
        self.len -= 1;
        Some(x)
    }
    fn front(&self) -> Option<&T> {
        self.buf[self.head].as_ref()
    }
    fn rear(&self) -> Option<&T> {
        if self.is_empty() {
            None
        } else {
            self.buf[(self.head + self.len - 1) % self.buf.len()].as_ref()
        }
    }
    /// overwrite-oldest mode used by log/telemetry buffers
    fn push_overwrite(&mut self, x: T) -> Option<T> {
        let evicted = if self.is_full() { self.dequeue() } else { None };
        let _ = self.enqueue(x);
        evicted
    }
}
fn q12() {
    let mut r = Rng(0x200C);
    for _ in 0..200 {
        let k = 1 + r.range(6);
        let (mut ring, mut model) = (Ring::new(k), VecDeque::new());
        for i in 0..200 {
            match r.range(4) {
                0 | 1 => {
                    let res = ring.enqueue(i);
                    if model.len() < k {
                        assert!(res.is_ok());
                        model.push_back(i);
                    } else {
                        assert_eq!(res, Err(i));
                    }
                }
                2 => assert_eq!(ring.dequeue(), model.pop_front()),
                _ => {
                    let ev = ring.push_overwrite(i);
                    let m = if model.len() == k {
                        model.pop_front()
                    } else {
                        None
                    };
                    model.push_back(i);
                    assert_eq!(ev, m);
                }
            }
            assert_eq!((ring.front(), ring.rear()), (model.front(), model.back()));
            assert_eq!(
                (ring.is_full(), ring.is_empty()),
                (model.len() == k, model.is_empty())
            );
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// Q13. LRU cache, NAIVE version: get(key) and put(key, value) with capacity c; evict the least recently used key. Baseline using a
// `VecDeque<K>` for recency order plus a `HashMap<K, V>` for values: a hit must FIND the key in the deque (O(n) scan) and move it to the
// back, so operations are O(n), not the required O(1). The real answer is a HashMap + doubly linked list (arena indices in Rust, see
// examples/data_structures/lru_cache.rs, or the dev.to article in the Read list). Interviewers ask for the naive one first, then
// "can you make get O(1)?". Rust wrinkle: `K: Clone + Hash + Eq` because the key lives in both structures; `VecDeque::remove(i)` is O(min(i, n-i)).
// Mistakes: forgetting that `put` of an existing key also refreshes recency; evicting before checking for an update.
// Verified against a timestamp model (evict the key with the smallest last-used stamp).
// ---------------------------------------------------------------------------------------------------------------------
struct NaiveLru {
    cap: usize,
    order: VecDeque<i32>, // front = least recently used
    map: HashMap<i32, i32>,
}
impl NaiveLru {
    fn new(cap: usize) -> Self {
        NaiveLru {
            cap,
            order: VecDeque::new(),
            map: HashMap::new(),
        }
    }
    fn touch(&mut self, k: i32) {
        if let Some(p) = self.order.iter().position(|&x| x == k) {
            self.order.remove(p);
        }
        self.order.push_back(k);
    }
    fn get(&mut self, k: i32) -> Option<i32> {
        let v = *self.map.get(&k)?;
        self.touch(k);
        Some(v)
    }
    fn put(&mut self, k: i32, v: i32) {
        if !self.map.contains_key(&k) && self.map.len() == self.cap {
            let old = self.order.pop_front().unwrap();
            self.map.remove(&old);
        }
        self.map.insert(k, v);
        self.touch(k);
    }
}
fn q13() {
    let mut c = NaiveLru::new(2);
    c.put(1, 1);
    c.put(2, 2);
    assert_eq!(c.get(1), Some(1));
    c.put(3, 3);
    assert_eq!(c.get(2), None);
    let mut r = Rng(0x200D);
    for _ in 0..100 {
        let cap = 1 + r.range(5);
        let mut lru = NaiveLru::new(cap);
        let mut model: HashMap<i32, (i32, u32)> = HashMap::new(); // key -> (value, last used stamp)
        let mut stamp = 0;
        for _ in 0..200 {
            stamp += 1;
            let k = r.int(0, 8);
            if r.range(2) == 0 {
                let got = lru.get(k);
                let want = model.get_mut(&k).map(|e| {
                    e.1 = stamp;
                    e.0
                });
                assert_eq!(got, want);
            } else {
                let v = r.int(0, 99);
                lru.put(k, v);
                if !model.contains_key(&k) && model.len() == cap {
                    let victim = *model.iter().min_by_key(|(_, e)| e.1).unwrap().0;
                    model.remove(&victim);
                }
                model.insert(k, (v, stamp));
            }
        }
    }
}

fn main() {
    q2();
    println!("Q2: ok");
    q3();
    println!("Q3: ok");
    q12();
    println!("Q12: ok");
    q13();
    println!("Q13: ok");
}

#[cfg(test)]
mod tests {
    use super::*;

    // every check main() runs, one test each
    #[test]
    fn q2_checks() {
        q2();
    }
    #[test]
    fn q3_checks() {
        q3();
    }
    #[test]
    fn q12_checks() {
        q12();
    }
    #[test]
    fn q13_checks() {
        q13();
    }

    // behaviour the header promises
    #[test]
    fn min_stack_remembers_the_minimum_under_each_element() {
        let mut s = MinMaxStack::new();
        for v in [3, 1, 2] {
            s.push(v);
        }
        assert_eq!((s.min(), s.max()), (Some(1), Some(3)));
        s.pop();
        s.pop();
        assert_eq!((s.min(), s.top()), (Some(3), Some(3)));
    }
    #[test]
    fn ring_refuses_a_push_when_full() {
        let mut r = Ring::new(2);
        assert!(r.enqueue(1).is_ok() && r.enqueue(2).is_ok());
        assert_eq!(r.enqueue(3), Err(3));
        assert_eq!(r.dequeue(), Some(1));
    }
}
