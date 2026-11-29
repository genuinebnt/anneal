//! RECIPE 4744 (interview): doubly linked list interview questions in Rust: a safe deque with Rc<RefCell> and Weak, and the same deque on indices (an arena).
//! LEVEL: advanced
//! Use in: coding interviews (LeetCode-style `Option<Box<ListNode>>`), and any code that builds lists, stacks or deques by hand.   Run: cargo run --release --example linked_lists_with_back_pointers
//! COMMON USES: LRU-cache lists, deques with O(1) removal by handle, back pointers without leaks, arenas instead of unsafe.
#![allow(dead_code)]
//! Read: https://www.techinterview.org/post/3233460609/linked-list-interview-patterns/ , https://rust-unofficial.github.io/too-many-lists/ ,
//! https://dev.to/seanchen1991/implementing-an-lru-cache-in-rust-33pp , https://interviewing.io/rust-interview-questions , https://www.techinterviewhandbook.org/grind75
//! See also (unsafe doubly linked list, not rewritten here): examples/unsafe_ffi/nonnull_linked_list.rs
//! Part 6 of 6 of the linked-list questions. Before: linked_lists_stack_and_drop.rs (Q18-Q19).
//!
//! QUESTION BANK
//! Q20. Implement a doubly linked list safely with Rc<RefCell> and Weak. [Hard] [asked: common]
//! Q21. Implement a doubly linked list with indices (arena); when would you reach for unsafe NonNull? [Hard] [asked: common]

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::rc::{Rc, Weak};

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

// ---------------------------------------------------------------------------------------------------------------------
// Q20. Implement a DOUBLY linked deque safely: push/pop at both ends O(1). Each node needs a forward and a backward pointer, i.e. two
// owners per node, which `Box` cannot express. Standard safe answer: `next: Option<Rc<RefCell<Node>>>` (strong, owning) and
// `prev: Option<Weak<RefCell<Node>>>` (weak, non-owning), so the ring of pointers is NOT a ref-count cycle (no leak). Deque holds a strong
// `head` and `tail`. Costs: a refcount touch per hop, runtime borrow checks, and you cannot return `&T` out of a `RefCell` (peek returns a `Ref`
// or clones through a closure). Pop must prove it holds the LAST strong ref (`Rc::try_unwrap`), which is why we clear the neighbour's
// pointer to the node first. Drop: iterative via `pop_front` (Q18); Weak does not keep anything alive.
// Mistakes: both directions strong (leak: counts never reach 0); holding a `borrow_mut()` across a call that borrows again (runtime panic);
// forgetting the single-element case (head and tail are the same node). Follow-ups: LRU cache (see data_structures/lru_cache.rs, uses
// indices), why std's LinkedList uses `NonNull`, cursor API.
// ---------------------------------------------------------------------------------------------------------------------
type DLink<T> = Option<Rc<RefCell<DNode<T>>>>;
struct DNode<T> {
    elem: T,
    next: DLink<T>,
    prev: Option<Weak<RefCell<DNode<T>>>>,
}
struct RcDeque<T> {
    head: DLink<T>,
    tail: DLink<T>,
}
impl<T> RcDeque<T> {
    fn new() -> Self {
        RcDeque {
            head: None,
            tail: None,
        }
    }
    fn push_back(&mut self, elem: T) {
        let n = Rc::new(RefCell::new(DNode {
            elem,
            next: None,
            prev: None,
        }));
        match self.tail.take() {
            Some(old) => {
                n.borrow_mut().prev = Some(Rc::downgrade(&old));
                old.borrow_mut().next = Some(n.clone());
                self.tail = Some(n);
            }
            None => {
                self.head = Some(n.clone());
                self.tail = Some(n);
            }
        }
    }
    fn push_front(&mut self, elem: T) {
        let n = Rc::new(RefCell::new(DNode {
            elem,
            next: None,
            prev: None,
        }));
        match self.head.take() {
            Some(old) => {
                old.borrow_mut().prev = Some(Rc::downgrade(&n));
                n.borrow_mut().next = Some(old);
                self.head = Some(n);
            }
            None => {
                self.tail = Some(n.clone());
                self.head = Some(n);
            }
        }
    }
    fn pop_front(&mut self) -> Option<T> {
        self.head.take().map(|old| {
            let nx = old.borrow_mut().next.take();
            match nx {
                Some(nx) => {
                    nx.borrow_mut().prev = None;
                    self.head = Some(nx);
                }
                None => {
                    self.tail.take(); // the second strong ref to `old`
                }
            }
            Rc::try_unwrap(old)
                .ok()
                .expect("last strong ref")
                .into_inner()
                .elem
        })
    }
    fn pop_back(&mut self) -> Option<T> {
        self.tail.take().map(|old| {
            let pv = old.borrow_mut().prev.take().and_then(|w| w.upgrade());
            match pv {
                Some(pv) => {
                    pv.borrow_mut().next.take(); // drops the strong ref to `old`
                    self.tail = Some(pv);
                }
                None => {
                    self.head.take();
                }
            }
            Rc::try_unwrap(old)
                .ok()
                .expect("last strong ref")
                .into_inner()
                .elem
        })
    }
    fn peek_front<R>(&self, f: impl FnOnce(&T) -> R) -> Option<R> {
        self.head.as_ref().map(|n| f(&n.borrow().elem))
    }
    fn forward(&self) -> Vec<T>
    where
        T: Clone,
    {
        let (mut out, mut cur) = (Vec::new(), self.head.clone());
        while let Some(n) = cur {
            out.push(n.borrow().elem.clone());
            cur = n.borrow().next.clone();
        }
        out
    }
    fn backward(&self) -> Vec<T>
    where
        T: Clone,
    {
        let (mut out, mut cur) = (Vec::new(), self.tail.clone());
        while let Some(n) = cur {
            out.push(n.borrow().elem.clone());
            cur = n.borrow().prev.as_ref().and_then(|w| w.upgrade());
        }
        out
    }
}
impl<T> Drop for RcDeque<T> {
    fn drop(&mut self) {
        while self.pop_front().is_some() {}
    }
}
fn q20() {
    let mut d = RcDeque::new();
    let mut model: VecDeque<i32> = VecDeque::new();
    let mut r = Rng(0x2020);
    for step in 0..6000 {
        let v = step;
        match r.range(4) {
            0 => {
                d.push_back(v);
                model.push_back(v);
            }
            1 => {
                d.push_front(v);
                model.push_front(v);
            }
            2 => assert_eq!(d.pop_front(), model.pop_front()),
            _ => assert_eq!(d.pop_back(), model.pop_back()),
        }
        assert_eq!(d.peek_front(|x| *x), model.front().copied());
        if step % 97 == 0 {
            assert_eq!(d.forward(), model.iter().copied().collect::<Vec<_>>());
            assert_eq!(
                d.backward(),
                model.iter().rev().copied().collect::<Vec<_>>()
            );
        }
    }
    // Weak does not own: after the deque drops, an observer's Weak is dead (no leak, no cycle).
    let mut d2 = RcDeque::new();
    d2.push_back(1);
    d2.push_back(2);
    let w = Rc::downgrade(d2.head.as_ref().unwrap());
    assert_eq!(
        Rc::weak_count(d2.head.as_ref().unwrap()),
        2,
        "our observer + node 2's prev pointer"
    );
    drop(d2);
    assert!(w.upgrade().is_none());
    let mut big = RcDeque::new();
    for i in 0..200_000 {
        big.push_back(i);
    }
    drop(big); // iterative Drop: no stack overflow
}

// ---------------------------------------------------------------------------------------------------------------------
// Q21. The same deque with INDICES (an arena), supporting O(1) removal of an arbitrary element by HANDLE (the LRU-cache building block).
// Nodes live in a `Vec<Slot<T>>`; `prev/next` are `usize` (NIL = usize::MAX); freed slots go on a free list and are reused.
// No Rc, no RefCell, no unsafe, no per-node allocation; it is faster than Q20 and trivially `Send`. Costs: handles can go stale after
// removal+reuse (production code adds a generation counter), and the arena only grows to the high-water mark.
// WHEN UNSAFE: `std::collections::LinkedList` and many crates use `Option<NonNull<Node<T>>>` with `Box::into_raw`/`from_raw`
// because they need a stable node address, no handle indirection and `Iterator`/cursor APIs returning `&T`. That version needs
// invariants (head/tail consistency, unique ownership, PhantomData for variance and dropck); it is worked through in
// examples/unsafe_ffi/nonnull_linked_list.rs and deliberately not rewritten here. `Option<NonNull<_>>` and `Option<Box<_>>` are both
// pointer-sized thanks to the null-pointer niche; checked below.
// Mistakes: unlinking without fixing head/tail; reading a removed slot. Follow-ups: add a generation to handles; implement LRU on top.
// ---------------------------------------------------------------------------------------------------------------------
const NIL: usize = usize::MAX;
struct Slot<T> {
    elem: Option<T>,
    prev: usize,
    next: usize,
}
struct IdxDeque<T> {
    slots: Vec<Slot<T>>,
    free: Vec<usize>,
    head: usize,
    tail: usize,
    len: usize,
}
impl<T> IdxDeque<T> {
    fn new() -> Self {
        IdxDeque {
            slots: Vec::new(),
            free: Vec::new(),
            head: NIL,
            tail: NIL,
            len: 0,
        }
    }
    fn alloc(&mut self, elem: T) -> usize {
        let s = Slot {
            elem: Some(elem),
            prev: NIL,
            next: NIL,
        };
        match self.free.pop() {
            Some(i) => {
                self.slots[i] = s;
                i
            }
            None => {
                self.slots.push(s);
                self.slots.len() - 1
            }
        }
    }
    fn push_back(&mut self, elem: T) -> usize {
        let i = self.alloc(elem);
        self.slots[i].prev = self.tail;
        if self.tail != NIL {
            self.slots[self.tail].next = i
        } else {
            self.head = i
        }
        self.tail = i;
        self.len += 1;
        i
    }
    fn push_front(&mut self, elem: T) -> usize {
        let i = self.alloc(elem);
        self.slots[i].next = self.head;
        if self.head != NIL {
            self.slots[self.head].prev = i
        } else {
            self.tail = i
        }
        self.head = i;
        self.len += 1;
        i
    }
    /// O(1) removal of any live handle.
    fn remove(&mut self, i: usize) -> Option<T> {
        let elem = self.slots[i].elem.take()?;
        let (p, n) = (self.slots[i].prev, self.slots[i].next);
        if p != NIL {
            self.slots[p].next = n
        } else {
            self.head = n
        }
        if n != NIL {
            self.slots[n].prev = p
        } else {
            self.tail = p
        }
        self.free.push(i);
        self.len -= 1;
        Some(elem)
    }
    fn pop_front(&mut self) -> Option<T> {
        if self.head == NIL {
            None
        } else {
            self.remove(self.head)
        }
    }
    fn pop_back(&mut self) -> Option<T> {
        if self.tail == NIL {
            None
        } else {
            self.remove(self.tail)
        }
    }
    fn iter(&self) -> impl Iterator<Item = &T> {
        let mut cur = self.head;
        std::iter::from_fn(move || {
            if cur == NIL {
                return None;
            }
            let s = &self.slots[cur];
            cur = s.next;
            s.elem.as_ref()
        })
    }
}
fn q21() {
    let mut d = IdxDeque::new();
    let mut model: VecDeque<(usize, i32)> = VecDeque::new(); // (handle, value)
    let mut r = Rng(0x2121);
    for step in 0..6000 {
        let v = step;
        match r.range(5) {
            0 => model.push_back((d.push_back(v), v)),
            1 => model.push_front((d.push_front(v), v)),
            2 => assert_eq!(d.pop_front(), model.pop_front().map(|x| x.1)),
            3 => assert_eq!(d.pop_back(), model.pop_back().map(|x| x.1)),
            _ => {
                if !model.is_empty() {
                    let p = r.range(model.len());
                    let (h, val) = model.remove(p).unwrap();
                    assert_eq!(d.remove(h), Some(val));
                    assert_eq!(
                        d.remove(h),
                        None,
                        "second removal of the same handle is a no-op"
                    );
                }
            }
        }
        assert_eq!(d.len, model.len());
    }
    assert!(d.iter().copied().eq(model.iter().map(|x| x.1)));
    assert_eq!(
        std::mem::size_of::<Option<Box<ListNode>>>(),
        std::mem::size_of::<usize>()
    );
    assert_eq!(
        std::mem::size_of::<Option<std::ptr::NonNull<ListNode>>>(),
        std::mem::size_of::<usize>()
    );
    let _unused: Cell<u8> = Cell::new(0);
}

fn main() {
    q20();
    println!("Q20: ok");
    q21();
    println!("Q21: ok");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rc_deque_reads_the_same_both_ways() {
        let mut d = RcDeque::new();
        d.push_back(2);
        d.push_back(3);
        d.push_front(1);
        assert_eq!(d.forward(), [1, 2, 3]);
        assert_eq!(d.backward(), [3, 2, 1]);
        assert_eq!(d.pop_back(), Some(3));
        assert_eq!(d.pop_front(), Some(1));
    }

    #[test]
    fn index_deque_removes_by_handle_and_reuses_the_slot() {
        let mut d = IdxDeque::new();
        let a = d.push_back('a');
        let b = d.push_back('b');
        d.push_back('c');
        assert_eq!(d.remove(b), Some('b'));
        assert_eq!(d.iter().copied().collect::<String>(), "ac");
        let e = d.push_front('e');
        assert_eq!(e, b, "the freed slot is reused");
        assert_eq!(d.remove(a), Some('a'));
        assert_eq!(d.iter().copied().collect::<String>(), "ec");
    }
}
