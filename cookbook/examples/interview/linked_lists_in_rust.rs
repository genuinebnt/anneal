//! RECIPE 610 (interview): linked-list interview questions in Rust: reverse (whole, in k-groups, a sublist) and merge (two lists, k lists), with Box lists.
//! LEVEL: intermediate
//! Use in: coding interviews (LeetCode-style `Option<Box<ListNode>>`), and any code that builds lists, stacks or deques by hand.   Run: cargo run --release --example linked_lists_in_rust
//! COMMON USES: reverse/merge drills, splicing nodes without allocating, k-way merges with a heap, undo stacks.
#![allow(dead_code)]
//! Read: https://www.techinterview.org/post/3233460609/linked-list-interview-patterns/ , https://rust-unofficial.github.io/too-many-lists/ ,
//! https://dev.to/seanchen1991/implementing-an-lru-cache-in-rust-33pp , https://interviewing.io/rust-interview-questions , https://www.techinterviewhandbook.org/grind75
//! See also (unsafe doubly linked list, not rewritten here): examples/unsafe_ffi/nonnull_linked_list.rs
//! Part 1 of 6 of the linked-list questions. Next: linked_lists_one_pass_edits.rs (Q6-Q10).
//!
//! QUESTION BANK
//! Q1. Reverse a singly linked list, iteratively and recursively. [Easy] [asked: very common]
//! Q2. Reverse the nodes of a list k at a time (leave a short tail as is). [Hard] [asked: common]
//! Q3. Reverse the sublist between positions m and n (1-indexed) in one pass. [Medium] [asked: common]
//! Q4. Merge two sorted linked lists into one sorted list. [Easy] [asked: very common]
//! Q5. Merge k sorted linked lists. [Hard] [asked: very common]

// ---------------------------------------------------------------------------------------------------------------------
// Shared plumbing: seeded xorshift, the LeetCode ListNode and from_vec/to_vec.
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
/// The shape LeetCode gives you. Rust wrinkle: ownership is a TREE, so `next` is an owning `Option<Box<_>>` and every
/// rewiring is "take it out, change it, put it back" (`take()`), never "point at it".
struct ListNode {
    val: i32,
    next: Option<Box<ListNode>>,
}
type List = Option<Box<ListNode>>;
/// The compiler-generated Drop of this type is recursive (one stack frame per node). We write our own iterative Drop (see Q18),
/// which means we may never destructure a node by move (`let ListNode { next, .. } = *b` is error E0509): always use `take()`.
impl Drop for ListNode {
    fn drop(&mut self) {
        let mut cur = self.next.take();
        while let Some(mut n) = cur {
            cur = n.next.take(); // detach before `n` drops, so each drop is O(1) deep
        }
    }
}
fn from_vec(v: &[i32]) -> List {
    let mut head = None;
    for &x in v.iter().rev() {
        head = Some(Box::new(ListNode { val: x, next: head }));
    }
    head
}
fn to_vec(l: &List) -> Vec<i32> {
    let (mut out, mut cur) = (Vec::new(), l.as_deref());
    while let Some(n) = cur {
        out.push(n.val);
        cur = n.next.as_deref(); // as_deref(): &Option<Box<T>> -> Option<&T>, the read-only walk
    }
    out
}
/// Cursor to the empty slot after the last node: the `&mut Option<Box<_>>` pattern used all over this file.
/// `while cur.is_some() { cur = &mut cur.as_mut().unwrap().next }` is the form the borrow checker accepts (a `while let Some(n) = cur`
/// version moves `cur` and then cannot be used after the loop).
fn tail_slot(list: &mut List) -> &mut List {
    let mut cur = list;
    while cur.is_some() {
        cur = &mut cur.as_mut().unwrap().next;
    }
    cur
}

// ---------------------------------------------------------------------------------------------------------------------
// Q1. Reverse a linked list.
// Approach A (iterative): walk once; for each node `take()` its next, point it at the reversed prefix, push it on. O(n) time,
// O(1) space. Approach B (recursive): same with an accumulator (tail-call shaped, but Rust does not guarantee TCO, so depth is O(n)
// and 1M nodes overflow; the iterative form is the one to write).
// Rust wrinkle: `head = n.next.take(); n.next = prev; prev = Some(n);` is the three-move dance: you may not read n.next after moving n.
// Interviewer is testing: pointer rewiring without losing the rest of the list; empty and one-node cases.
// Mistakes: assigning `n.next = prev` before saving the old next (the rest of the list is dropped); trying `&mut` to everything.
// Follow-ups: reverse in place on a doubly linked list (swap prev/next); reverse using a stack (O(n) space); print in reverse without reversing.
// ---------------------------------------------------------------------------------------------------------------------
fn reverse(mut head: List) -> List {
    let mut prev = None;
    while let Some(mut n) = head {
        head = n.next.take();
        n.next = prev;
        prev = Some(n);
    }
    prev
}
fn reverse_rec(head: List) -> List {
    fn go(cur: List, prev: List) -> List {
        match cur {
            None => prev,
            Some(mut n) => {
                let next = n.next.take();
                n.next = prev;
                go(next, Some(n))
            }
        }
    }
    go(head, None)
}
fn q1() {
    assert!(reverse(None).is_none());
    assert_eq!(to_vec(&reverse(from_vec(&[7]))), vec![7]);
    let mut r = Rng(0x9E3779B97F4A7C15);
    for _ in 0..2000 {
        let v = rand_vec(&mut r, 30, -50, 50);
        let mut o = v.clone();
        o.reverse();
        assert_eq!(to_vec(&reverse(from_vec(&v))), o);
        assert_eq!(to_vec(&reverse_rec(from_vec(&v))), o);
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// Q2. Reverse nodes in k-group. 1->2->3->4->5, k=2 => 2->1->4->3->5 ; k=3 => 3->2->1->4->5. A final group shorter than k is untouched.
// Approach: check that k nodes remain (shared-borrow walk), reverse exactly k nodes with the Q1 loop, recurse on the rest, then append the
// recursion result to the tail of the reversed block. O(n) time, O(n/k) recursion (an iterative version splices with a cursor).
// Rust wrinkle: the "check first" pass uses `as_deref()` so no borrow is alive while we mutate; after reversing, the block's tail is the
// ORIGINAL head, which we already moved, so we find it with `tail_slot` (O(k)).
// Testing: off-by-one on the remaining count, k == 1, k > len. Mistake: reversing the short tail (spec says leave it).
// Follow-ups: do it in O(1) extra space and iteratively; alternate groups (reverse every other k).
// ---------------------------------------------------------------------------------------------------------------------
fn reverse_k_group(head: List, k: usize) -> List {
    if k <= 1 {
        return head;
    }
    let (mut seen, mut c) = (0, head.as_deref());
    while let Some(n) = c {
        seen += 1;
        if seen == k {
            break;
        }
        c = n.next.as_deref();
    }
    if seen < k {
        return head;
    }
    let mut rest = head;
    let mut block = None;
    for _ in 0..k {
        let mut n = rest.unwrap();
        rest = n.next.take();
        n.next = block;
        block = Some(n);
    }
    let tail = reverse_k_group(rest, k);
    *tail_slot(&mut block) = tail;
    block
}
fn q2() {
    assert_eq!(
        to_vec(&reverse_k_group(from_vec(&[1, 2, 3, 4, 5]), 2)),
        vec![2, 1, 4, 3, 5]
    );
    assert_eq!(
        to_vec(&reverse_k_group(from_vec(&[1, 2, 3, 4, 5]), 3)),
        vec![3, 2, 1, 4, 5]
    );
    assert!(reverse_k_group(None, 3).is_none());
    let mut r = Rng(0xA1B2C3D4E5F60789);
    for _ in 0..2000 {
        let v = rand_vec(&mut r, 25, -9, 9);
        let k = 1 + r.range(6);
        let mut o = Vec::new();
        for ch in v.chunks(k) {
            let mut c = ch.to_vec();
            if c.len() == k {
                c.reverse();
            }
            o.extend(c);
        }
        assert_eq!(to_vec(&reverse_k_group(from_vec(&v), k)), o);
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// Q3. Reverse the sublist from position m to n (1 <= m <= n <= len) in ONE pass. 1->2->3->4->5, m=2, n=4 => 1->4->3->2->5.
// Approach: advance a `&mut Option<Box<_>>` cursor to the slot holding node m, `take()` everything from there, reverse the first n-m+1
// nodes, splice the untouched rest on behind the reversed block, and put the block back in the slot. O(n) time, O(1) space.
// Rust wrinkle: the cursor is a mutable borrow of `head`; we may only return `head` after the cursor's last use (NLL makes that legal).
// Mistakes: forgetting to reconnect the rest; m == 1 (no predecessor; a cursor into `head` itself handles it with no dummy node).
// Follow-ups: reverse a whole list in the same call (m=1, n=len); do it recursively; reverse using only O(1) pointer swaps on a doubly list.
// ---------------------------------------------------------------------------------------------------------------------
fn reverse_between(mut head: List, m: usize, n: usize) -> List {
    let mut cur = &mut head;
    for _ in 0..m - 1 {
        cur = &mut cur.as_mut().unwrap().next;
    }
    let mut seg = cur.take();
    let mut prev = None;
    for _ in 0..(n - m + 1) {
        let mut node = seg.unwrap();
        seg = node.next.take();
        node.next = prev;
        prev = Some(node);
    }
    *tail_slot(&mut prev) = seg;
    *cur = prev;
    head
}
fn q3() {
    assert_eq!(
        to_vec(&reverse_between(from_vec(&[1, 2, 3, 4, 5]), 2, 4)),
        vec![1, 4, 3, 2, 5]
    );
    assert_eq!(to_vec(&reverse_between(from_vec(&[5]), 1, 1)), vec![5]);
    let mut r = Rng(0x0F1E2D3C4B5A6978);
    for _ in 0..2000 {
        let mut v = rand_vec(&mut r, 20, -9, 9);
        if v.is_empty() {
            v.push(1);
        }
        let m = 1 + r.range(v.len());
        let n = m + r.range(v.len() - m + 1);
        let mut o = v.clone();
        o[m - 1..n].reverse();
        assert_eq!(to_vec(&reverse_between(from_vec(&v), m, n)), o);
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// Q4. Merge two sorted lists into one sorted list (splice the existing nodes; do not allocate new ones). [1,2,4] + [1,3,4] => [1,1,2,3,4,4].
// Approach: a `tail: &mut Option<Box<_>>` always points at the empty slot where the next node goes. Pick the smaller head, detach it
// (`src.take()`, then restore `*src = node.next.take()`), store it in the slot, advance the slot. When one side runs out, move the other
// side in whole. O(n+m) time, O(1) space. (The recursive form is shorter but uses O(n) stack.)
// Rust wrinkle: the tail-cursor idiom replaces C's dummy head node; `*tail = Some(node); tail = &mut tail.as_mut().unwrap().next;`.
// Testing: <= vs < (stability), one empty list, all equal, negative values. Follow-ups: merge in descending order; merge k lists (Q5).
// ---------------------------------------------------------------------------------------------------------------------
fn merge_two(mut a: List, mut b: List) -> List {
    let mut head = None;
    let mut tail = &mut head;
    while a.is_some() && b.is_some() {
        let take_a = a.as_ref().unwrap().val <= b.as_ref().unwrap().val;
        let src = if take_a { &mut a } else { &mut b };
        let mut node = src.take().unwrap();
        *src = node.next.take();
        *tail = Some(node);
        tail = &mut tail.as_mut().unwrap().next;
    }
    *tail = if a.is_some() { a } else { b };
    head
}
fn q4() {
    assert_eq!(
        to_vec(&merge_two(from_vec(&[1, 2, 4]), from_vec(&[1, 3, 4]))),
        vec![1, 1, 2, 3, 4, 4]
    );
    assert!(merge_two(None, None).is_none());
    let mut r = Rng(0x1234_5678_9ABC_DEF1);
    for _ in 0..2000 {
        let (mut x, mut y) = (rand_vec(&mut r, 15, -20, 20), rand_vec(&mut r, 15, -20, 20));
        x.sort();
        y.sort();
        let mut o = [x.clone(), y.clone()].concat();
        o.sort();
        assert_eq!(to_vec(&merge_two(from_vec(&x), from_vec(&y))), o);
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// Q5. Merge k sorted lists (k up to 10^4, total n nodes). Approaches: (1) merge one by one: O(k*n). (2) min-heap of the k heads:
// O(n log k) time, O(k) space (needs a `BinaryHeap<Reverse<(i32, usize)>>` holding values + list index, nodes are taken from the lists).
// (3) divide and conquer (below): pair lists up and merge pairwise, log k rounds, each round touches n nodes: O(n log k), O(1) extra.
// Rust wrinkle: `Vec<Option<Box<ListNode>>>` is consumed with `into_iter`, moving whole lists into `merge_two`; no clones, no unsafe.
// The heap version cannot hold `&ListNode` refs while also mutating, which is why it stores the value + index instead.
// Testing: k = 0, lists that are empty, duplicates across lists. Follow-up: what if the lists are streams (iterators)? Heap of peekable.
// ---------------------------------------------------------------------------------------------------------------------
fn merge_k(mut lists: Vec<List>) -> List {
    if lists.is_empty() {
        return None;
    }
    while lists.len() > 1 {
        let mut next = Vec::with_capacity(lists.len() / 2 + 1);
        let mut it = lists.into_iter();
        while let Some(a) = it.next() {
            match it.next() {
                Some(b) => next.push(merge_two(a, b)),
                None => next.push(a),
            }
        }
        lists = next;
    }
    lists.pop().unwrap()
}
fn q5() {
    assert!(merge_k(vec![]).is_none());
    assert!(merge_k(vec![None, None]).is_none());
    let mut r = Rng(0xDEADBEEF12345);
    for _ in 0..2000 {
        let k = r.range(8);
        let mut all = Vec::new();
        let mut lists = Vec::new();
        for _ in 0..k {
            let mut v = rand_vec(&mut r, 8, -10, 10);
            v.sort();
            all.extend(v.clone());
            lists.push(from_vec(&v));
        }
        all.sort();
        assert_eq!(to_vec(&merge_k(lists)), all);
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
    fn k_group_leaves_a_short_tail_alone() {
        assert_eq!(
            to_vec(&reverse_k_group(from_vec(&[1, 2, 3, 4, 5]), 2)),
            [2, 1, 4, 3, 5]
        );
        assert_eq!(
            to_vec(&reverse_k_group(from_vec(&[1, 2, 3, 4, 5]), 3)),
            [3, 2, 1, 4, 5]
        );
    }

    #[test]
    fn sublist_and_merge_examples_from_the_questions() {
        assert_eq!(
            to_vec(&reverse_between(from_vec(&[1, 2, 3, 4, 5]), 2, 4)),
            [1, 4, 3, 2, 5]
        );
        assert_eq!(
            to_vec(&merge_two(from_vec(&[1, 2, 4]), from_vec(&[1, 3, 4]))),
            [1, 1, 2, 3, 4, 4]
        );
        assert_eq!(to_vec(&merge_k(vec![None, from_vec(&[2]), None])), [2]);
    }
}
