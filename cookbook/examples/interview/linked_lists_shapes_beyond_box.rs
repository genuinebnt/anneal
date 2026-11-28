//! RECIPE 4742 (interview): linked-list interview questions in Rust that Box cannot hold: cycles (Floyd), random pointers (deep copy), multilevel child lists.
//! LEVEL: intermediate
//! Use in: coding interviews (LeetCode-style `Option<Box<ListNode>>`), and any code that builds lists, stacks or deques by hand.   Run: cargo run --release --example linked_lists_shapes_beyond_box
//! COMMON USES: cycle detection in index graphs and iterators, deep-copying graphs of nodes, flattening nested structures.
#![allow(dead_code)]
//! Read: https://www.techinterview.org/post/3233460609/linked-list-interview-patterns/ , https://rust-unofficial.github.io/too-many-lists/ ,
//! https://dev.to/seanchen1991/implementing-an-lru-cache-in-rust-33pp , https://interviewing.io/rust-interview-questions , https://www.techinterviewhandbook.org/grind75
//! Part 4 of 6 of the linked-list questions. Before: linked_lists_puzzles.rs (Q11-Q14). Next: linked_lists_stack_and_drop.rs (Q18-Q19).
//!
//! QUESTION BANK
//! Q15. Detect a cycle and find where it starts (Floyd). Why can't you build one with Box? [Medium] [asked: very common]
//! Q16. Deep-copy a list whose nodes have a random pointer. [Medium] [asked: very common]
//! Q17. Flatten a multilevel list (nodes with child lists). [Medium] [asked: common]

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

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
fn to_vec(l: &List) -> Vec<i32> {
    let (mut out, mut cur) = (Vec::new(), l.as_deref());
    while let Some(n) = cur {
        out.push(n.val);
        cur = n.next.as_deref(); // as_deref(): &Option<Box<T>> -> Option<&T>, the read-only walk
    }
    out
}

// ---------------------------------------------------------------------------------------------------------------------
// Q15. Detect whether a list has a cycle and return the node where it begins (Floyd's tortoise and hare). O(n) time, O(1) space.
// Approach: slow moves 1, fast moves 2; if they meet there is a cycle. Then restart slow at head; moving both 1 step at a time they
// meet exactly at the cycle entry (distance argument: head->entry = k, meeting point is k steps before the entry going around).
// Brute force oracle: walk with a HashSet of visited nodes (O(n) space).
// WHY NOT BOX: `Box` is unique ownership, so a `Box` list is a TREE: no node can be reachable from itself, a cycle is impossible by
// construction, and the question is meaningless for LeetCode's Rust `ListNode`. (LeetCode's Rust version just does not offer cycle problems.)
// To express one you need shared ownership (`Rc<RefCell<..>>`, which LEAKS because the count never reaches zero, unless a back edge is
// `Weak`), or an ARENA: nodes in a `Vec` and `next: Option<usize>`. The arena is the clean answer; both are shown.
// Mistakes: moving fast without checking `fast.next` first; comparing values instead of identity (indices / `Rc::ptr_eq`).
// Follow-ups: cycle length; remove the cycle; happy-number and duplicate-number-in-array problems (same algorithm, Floyd on a function).
// ---------------------------------------------------------------------------------------------------------------------
fn cycle_entry(next: &[Option<usize>], head: Option<usize>) -> Option<usize> {
    let h = head?;
    let (mut slow, mut fast) = (h, h);
    loop {
        fast = next[fast]?;
        fast = next[fast]?;
        slow = next[slow]?;
        if slow == fast {
            break;
        }
    }
    slow = h;
    while slow != fast {
        slow = next[slow]?;
        fast = next[fast]?;
    }
    Some(slow)
}
fn cycle_entry_set(next: &[Option<usize>], head: Option<usize>) -> Option<usize> {
    let (mut seen, mut cur) = (HashSet::new(), head);
    while let Some(i) = cur {
        if !seen.insert(i) {
            return Some(i);
        }
        cur = next[i];
    }
    None
}
struct RcN {
    val: i32,
    next: RefCell<Option<Rc<RcN>>>,
}
fn floyd_rc(head: &Rc<RcN>) -> bool {
    let (mut slow, mut fast) = (head.clone(), head.clone());
    loop {
        let f1 = fast.next.borrow().clone();
        let Some(f1) = f1 else { return false };
        let f2 = f1.next.borrow().clone();
        let Some(f2) = f2 else { return false };
        fast = f2;
        let s = slow.next.borrow().clone().unwrap();
        slow = s;
        if Rc::ptr_eq(&slow, &fast) {
            return true;
        }
    }
}
fn q15() {
    let mut r = Rng(0x1515);
    for _ in 0..2000 {
        let n = r.range(12);
        let mut perm: Vec<usize> = (0..n).collect();
        for i in (1..n).rev() {
            perm.swap(i, r.range(i + 1));
        }
        let mut next = vec![None; n];
        for w in 0..n.saturating_sub(1) {
            next[perm[w]] = Some(perm[w + 1]);
        }
        let mut entry = None;
        if n > 0 && r.range(2) == 0 {
            let p = r.range(n);
            next[perm[n - 1]] = Some(perm[p]); // tail points back to position p
            entry = Some(perm[p]);
        }
        let head = perm.first().copied();
        assert_eq!(cycle_entry(&next, head), entry);
        assert_eq!(cycle_entry_set(&next, head), entry);
    }
    // The Rc<RefCell> shape: a 3-cycle exists, Floyd finds it, and it leaks until we break it.
    let mk = |v| {
        Rc::new(RcN {
            val: v,
            next: RefCell::new(None),
        })
    };
    let (a, b, c) = (mk(1), mk(2), mk(3));
    *a.next.borrow_mut() = Some(b.clone());
    *b.next.borrow_mut() = Some(c.clone());
    assert!(!floyd_rc(&a));
    *c.next.borrow_mut() = Some(a.clone());
    assert!(floyd_rc(&a));
    assert_eq!(
        Rc::strong_count(&a),
        2,
        "variable + c.next: dropping the variable alone would leak the ring"
    );
    *c.next.borrow_mut() = None; // break the cycle so everything frees
    assert_eq!(Rc::strong_count(&a), 1);
    assert_eq!(a.val + b.val + c.val, 6);
}

// ---------------------------------------------------------------------------------------------------------------------
// Q16. Each node has `next` and a `random` pointer to any node (or null). Return a DEEP copy. O(n) time.
// Approaches: (1) HashMap old node -> new node, two passes, O(n) space. (2) interleave copies after each original, set randoms, split:
// O(1) space but needs aliasing mutation of two lists at once. Rust wrinkle: "pointer to any node" is aliasing, so the idiomatic model is
// an ARENA: `Vec<Node>` with `next/random: Option<usize>`; indices are Copy and a copy is `HashMap<old_index, new_index>` (here a Vec map).
// Copying "the nodes" of an arena is just `Vec::clone`, which makes the question trivial; the interview version is to rebuild in LIST order
// (so positions are compact and independent of the old arena). With `Rc<RefCell<Node>>` the map would key on `Rc::as_ptr`.
// Testing: random pointing to None / self / earlier / later nodes; copy is independent (mutate copy, original unchanged).
// Mistakes: copying the pointer instead of the pointee (shallow copy); forgetting random == None.
// ---------------------------------------------------------------------------------------------------------------------
#[derive(Clone)]
struct RNode {
    val: i32,
    next: Option<usize>,
    random: Option<usize>,
}
struct RList {
    nodes: Vec<RNode>,
    head: Option<usize>,
}
fn order(l: &RList) -> Vec<usize> {
    let (mut o, mut c) = (Vec::new(), l.head);
    while let Some(i) = c {
        o.push(i);
        c = l.nodes[i].next;
    }
    o
}
fn copy_random_list(l: &RList) -> RList {
    let ord = order(l);
    let map: HashMap<usize, usize> = ord
        .iter()
        .enumerate()
        .map(|(new, &old)| (old, new))
        .collect();
    let nodes = ord
        .iter()
        .enumerate()
        .map(|(new, &old)| RNode {
            val: l.nodes[old].val,
            next: if new + 1 < ord.len() {
                Some(new + 1)
            } else {
                None
            },
            random: l.nodes[old].random.map(|t| map[&t]),
        })
        .collect();
    RList {
        nodes,
        head: if ord.is_empty() { None } else { Some(0) },
    }
}
fn q16() {
    let mut r = Rng(0x1616);
    for _ in 0..2000 {
        let n = r.range(10);
        let mut perm: Vec<usize> = (0..n).collect();
        for i in (1..n).rev() {
            perm.swap(i, r.range(i + 1));
        }
        let mut nodes: Vec<RNode> = (0..n)
            .map(|_| RNode {
                val: r.int(-9, 9),
                next: None,
                random: None,
            })
            .collect();
        for w in 0..n.saturating_sub(1) {
            nodes[perm[w]].next = Some(perm[w + 1]);
        }
        for node in nodes.iter_mut() {
            node.random = if r.range(3) == 0 {
                None
            } else {
                Some(r.range(n))
            };
        }
        let l = RList {
            nodes,
            head: perm.first().copied(),
        };
        let mut c = copy_random_list(&l);
        let (po, pc) = (order(&l), order(&c));
        assert_eq!(po.len(), pc.len());
        let pos: HashMap<usize, usize> = po.iter().enumerate().map(|(p, &i)| (i, p)).collect();
        for (p, &i) in po.iter().enumerate() {
            let (o, n2) = (&l.nodes[i], &c.nodes[pc[p]]);
            assert_eq!(o.val, n2.val);
            assert_eq!(
                o.random.map(|t| pos[&t]),
                n2.random.map(|t| order_pos(&pc, t))
            );
        }
        if let Some(h) = c.head {
            c.nodes[h].val += 1000; // independence: the original is untouched
            assert_ne!(l.nodes[l.head.unwrap()].val, c.nodes[h].val);
        }
    }
}
fn order_pos(ord: &[usize], idx: usize) -> usize {
    ord.iter().position(|&i| i == idx).unwrap()
}

// ---------------------------------------------------------------------------------------------------------------------
// Q17. Flatten a multilevel list: each node may have a `child` list (which may have children); splice so the output visits
// a node, then its whole child list (recursively), then continues with `next`. 1-2-3 with 2.child = 7-8 => 1,2,7,8,3.
// Approach: explicit stack of unvisited `next` tails: visit a node, push its `next`, push its `child` last so it is popped first.
// O(n) time, O(depth) stack space (recursion would also be O(depth), but a hostile input can be 100k levels deep).
// Rust wrinkle: unlike Q15, `next` AND `child` are both owning `Box`es, so this structure is still a tree and needs no Rc: moving the
// boxes onto a `Vec<Box<_>>` stack is the borrow-checker-friendly way to "remember where to continue". We `take()` both links off.
// Testing: child at head/tail, nested children, empty. Follow-ups: the doubly-linked LeetCode 430 variant (also fix `prev`); unflatten.
// ---------------------------------------------------------------------------------------------------------------------
struct MNode {
    val: i32,
    next: Option<Box<MNode>>,
    child: Option<Box<MNode>>,
}
fn flatten(head: Option<Box<MNode>>) -> List {
    let mut out = None;
    let mut tail = &mut out;
    let mut stack: Vec<Box<MNode>> = head.into_iter().collect();
    while let Some(mut n) = stack.pop() {
        if let Some(nx) = n.next.take() {
            stack.push(nx);
        }
        if let Some(c) = n.child.take() {
            stack.push(c);
        }
        *tail = Some(Box::new(ListNode {
            val: n.val,
            next: None,
        }));
        tail = &mut tail.as_mut().unwrap().next;
    }
    out
}
fn build_multilevel(r: &mut Rng, depth: usize) -> Option<Box<MNode>> {
    let len = if depth > 3 { 0 } else { r.range(4) };
    let mut items = Vec::new();
    for _ in 0..len {
        let v = r.int(-9, 9);
        let child = if r.range(3) == 0 {
            build_multilevel(r, depth + 1)
        } else {
            None
        };
        items.push((v, child));
    }
    let mut head = None;
    for (v, child) in items.into_iter().rev() {
        head = Some(Box::new(MNode {
            val: v,
            next: head,
            child,
        }));
    }
    head
}
fn preorder_oracle(n: &Option<Box<MNode>>, out: &mut Vec<i32>) {
    let mut cur = n.as_deref();
    while let Some(x) = cur {
        out.push(x.val);
        preorder_oracle(&x.child, out);
        cur = x.next.as_deref();
    }
}
fn q17() {
    let child = Some(Box::new(MNode {
        val: 7,
        next: Some(Box::new(MNode {
            val: 8,
            next: None,
            child: None,
        })),
        child: None,
    }));
    let three = Some(Box::new(MNode {
        val: 3,
        next: None,
        child: None,
    }));
    let two = Some(Box::new(MNode {
        val: 2,
        next: three,
        child,
    }));
    let one = Some(Box::new(MNode {
        val: 1,
        next: two,
        child: None,
    }));
    assert_eq!(to_vec(&flatten(one)), vec![1, 2, 7, 8, 3]);
    let mut r = Rng(0x1717);
    for _ in 0..2000 {
        let h = build_multilevel(&mut r, 0);
        let mut expect = Vec::new();
        preorder_oracle(&h, &mut expect);
        assert_eq!(to_vec(&flatten(h)), expect);
    }
}

fn main() {
    q15();
    println!("Q15: ok");
    q16();
    println!("Q16: ok");
    q17();
    println!("Q17: ok");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn floyd_finds_where_the_cycle_starts() {
        // 0 -> 1 -> 2 -> 3 -> back to 1
        let next = [Some(1), Some(2), Some(3), Some(1)];
        assert_eq!(cycle_entry(&next, Some(0)), Some(1));
        assert_eq!(cycle_entry(&[Some(1), None], Some(0)), None);
        assert_eq!(cycle_entry(&next, None), None);
    }
}
