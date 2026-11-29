//! RECIPE 5251 (interview): "implement it yourself" Rust questions: a generic Stack, a Queue from two stacks, and a linked stack with iter, iter_mut, into_iter and a Drop that survives a million nodes.
//! LEVEL: advanced
//! Use in: Rust interviews that ask you to rebuild a std type, and as a tour of where `unsafe` is justified (every unsafe block here has a SAFETY comment).   Run: cargo run --release --example implement_std_from_scratch_stacks_and_queues
//! COMMON USES: undo stacks, amortized analysis, the three iterator flavours, the Drop of a long recursive type.
#![allow(dead_code)]
//! Read: https://rust-unofficial.github.io/too-many-lists/ , https://doc.rust-lang.org/nomicon/vec/vec.html , https://doc.rust-lang.org/nomicon/arc-mutex/arc.html
//! Part 3 of 8 of the "implement it yourself" questions. Before: implement_std_from_scratch_box_and_rc.rs (Q2-Q3). Next: implement_std_from_scratch_hashmap_and_string.rs (Q6-Q7).
//!
//! QUESTION BANK
//! Q4. Implement a generic Stack and a Queue from two stacks with amortized O(1) operations. [Easy] [asked: very common]
//! Q5. Implement a singly linked stack with iter, iter_mut, into_iter, and a Drop that survives a million nodes. [Medium] [asked: very common]

use std::collections::VecDeque;

// ---------------------------------------------------------------------------------------------------------------------
// Shared plumbing: seeded xorshift.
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
}

// ---------------------------------------------------------------------------------------------------------------------
// Q4. A generic Stack, and a Queue built from two stacks.
// Stack = a `Vec` with push/pop/peek. Queue from two stacks: `push` goes onto `inbox`; `pop` takes from `outbox`, and only when `outbox` is empty does
// it pour the whole inbox over (reversing the order). Each element is moved at most once, so any sequence of n operations costs O(n):
// AMORTIZED O(1) per operation, though a single pop can cost O(n).
// Rust wrinkle: pouring is `while let Some(x) = self.inbox.pop() { self.outbox.push(x) }`: ownership moves element by element, no clones, and `T` needs
// no bounds. `peek` takes `&mut self` because it may pour (or restructure with `as_slice().last()` tricks); say why in the interview.
// Interviewer is testing: the amortized argument (each element moves at most twice), not pouring when outbox is non-empty (breaks FIFO order).
// Mistakes: pouring on every pop (O(n) each); pouring while outbox still has items; claiming worst-case O(1).
// Follow-ups: stack from two queues; min-stack in O(1); a ring-buffer queue (`VecDeque`); concurrent queues (channels).
// ---------------------------------------------------------------------------------------------------------------------
#[derive(Default)]
struct Stack<T> {
    v: Vec<T>,
}
impl<T> Stack<T> {
    fn new() -> Self {
        Stack { v: Vec::new() }
    }
    fn push(&mut self, x: T) {
        self.v.push(x);
    }
    fn pop(&mut self) -> Option<T> {
        self.v.pop()
    }
    fn peek(&self) -> Option<&T> {
        self.v.last()
    }
    fn len(&self) -> usize {
        self.v.len()
    }
}
#[derive(Default)]
struct Queue<T> {
    inbox: Stack<T>,
    outbox: Stack<T>,
    moves: usize, // how many element transfers happened (for the amortized check)
}
impl<T> Queue<T> {
    fn new() -> Self {
        Queue {
            inbox: Stack::new(),
            outbox: Stack::new(),
            moves: 0,
        }
    }
    fn push(&mut self, x: T) {
        self.inbox.push(x);
    }
    fn refill(&mut self) {
        if self.outbox.len() == 0 {
            while let Some(x) = self.inbox.pop() {
                self.outbox.push(x);
                self.moves += 1;
            }
        }
    }
    fn pop(&mut self) -> Option<T> {
        self.refill();
        self.outbox.pop()
    }
    fn peek(&mut self) -> Option<&T> {
        self.refill();
        self.outbox.peek()
    }
    fn len(&self) -> usize {
        self.inbox.len() + self.outbox.len()
    }
}
fn q4() {
    let mut q = Queue::new();
    (1..=3).for_each(|x| q.push(x));
    assert_eq!(q.pop(), Some(1));
    q.push(4);
    assert_eq!((q.peek().copied(), q.len()), (Some(2), 3));
    let mut r = Rng(0x0404_4040_0404_4040);
    let (mut q, mut model, mut pushes) = (Queue::new(), VecDeque::new(), 0usize);
    for i in 0..30_000u32 {
        if r.range(5) < 3 {
            q.push(i);
            model.push_back(i);
            pushes += 1;
        } else {
            assert_eq!(q.pop(), model.pop_front());
        }
        if i % 11 == 0 {
            assert_eq!(q.peek().copied(), model.front().copied());
        }
        assert_eq!(q.len(), model.len());
    }
    assert!(
        q.moves <= pushes,
        "each element moves between the stacks at most once: amortized O(1)"
    );
    let mut s = Stack::new();
    s.push('a');
    assert_eq!(s.peek(), Some(&'a'));
    assert_eq!((s.pop(), s.pop()), (Some('a'), None));
}

// ---------------------------------------------------------------------------------------------------------------------
// Q5. A singly linked stack with `iter`, `iter_mut`, `into_iter`, and a Drop that survives a million nodes.
// `Option<Box<Node<T>>>` head; push = new node pointing at the old head; pop = `take()` the head and promote its `next`. Three iterators:
// `Iter` holds `Option<&Node>` and advances with `as_deref`; `IterMut` holds `Option<&mut Node>` and advances with `take()` so the unique borrow
// is MOVED (not reborrowed twice); `IntoIter` wraps the list and pops.
// Rust wrinkle: the default recursive Drop of a `Box` chain recurses once per node and overflows the stack around 100k nodes: write an iterative
// Drop that unlinks nodes one at a time. And `IterMut::next` must `take()` its cursor: `self.next.as_deref_mut()` alone would not compile because the
// returned `&mut T` would overlap the cursor's own borrow.
// Interviewer is testing: Option/Box ownership dance, lifetimes on iterator structs, the Drop overflow trap. (See linked_lists_stack_and_drop.rs for the Drop trap.)
// Mistakes: forgetting `take()` in pop (fights the borrow checker); recursive Drop; `peek` returning a clone.
// Follow-ups: a persistent `Rc` list with structural sharing; doubly linked list (Rc/Weak, or unsafe NonNull); queue with a tail pointer.
// ---------------------------------------------------------------------------------------------------------------------
type Link<T> = Option<Box<LNode<T>>>;
struct LNode<T> {
    elem: T,
    next: Link<T>,
}
struct List<T> {
    head: Link<T>,
    len: usize,
}
impl<T> List<T> {
    fn new() -> Self {
        List { head: None, len: 0 }
    }
    fn push(&mut self, elem: T) {
        let next = self.head.take();
        self.head = Some(Box::new(LNode { elem, next }));
        self.len += 1;
    }
    fn pop(&mut self) -> Option<T> {
        self.head.take().map(|n| {
            self.head = n.next;
            self.len -= 1;
            n.elem
        })
    }
    fn peek(&self) -> Option<&T> {
        self.head.as_ref().map(|n| &n.elem)
    }
    fn peek_mut(&mut self) -> Option<&mut T> {
        self.head.as_mut().map(|n| &mut n.elem)
    }
    fn iter(&self) -> Iter<'_, T> {
        Iter {
            next: self.head.as_deref(),
        }
    }
    fn iter_mut(&mut self) -> IterMut<'_, T> {
        IterMut {
            next: self.head.as_deref_mut(),
        }
    }
}
impl<T> Drop for List<T> {
    fn drop(&mut self) {
        let mut cur = self.head.take();
        while let Some(mut n) = cur {
            cur = n.next.take(); // detach before the node drops: its Drop then sees `next == None` and does not recurse
        }
    }
}
struct Iter<'a, T> {
    next: Option<&'a LNode<T>>,
}
impl<'a, T> Iterator for Iter<'a, T> {
    type Item = &'a T;
    fn next(&mut self) -> Option<&'a T> {
        self.next.map(|n| {
            self.next = n.next.as_deref();
            &n.elem
        })
    }
}
struct IterMut<'a, T> {
    next: Option<&'a mut LNode<T>>,
}
impl<'a, T> Iterator for IterMut<'a, T> {
    type Item = &'a mut T;
    fn next(&mut self) -> Option<&'a mut T> {
        self.next.take().map(|n| {
            self.next = n.next.as_deref_mut();
            &mut n.elem
        })
    }
}
struct IntoIter<T>(List<T>);
impl<T> Iterator for IntoIter<T> {
    type Item = T;
    fn next(&mut self) -> Option<T> {
        self.0.pop()
    }
}
impl<T> IntoIterator for List<T> {
    type Item = T;
    type IntoIter = IntoIter<T>;
    fn into_iter(self) -> IntoIter<T> {
        IntoIter(self)
    }
}
impl<'a, T> IntoIterator for &'a List<T> {
    type Item = &'a T;
    type IntoIter = Iter<'a, T>;
    fn into_iter(self) -> Iter<'a, T> {
        self.iter()
    }
}
fn q5() {
    let mut l = List::new();
    assert!(l.pop().is_none() && l.peek().is_none());
    let mut r = Rng(0x0505_5050_0505_5050);
    let mut model: Vec<i64> = Vec::new();
    for _ in 0..30_000 {
        match r.range(4) {
            0 | 1 => {
                let x = r.range(1000) as i64;
                l.push(x);
                model.push(x);
            }
            2 => assert_eq!(l.pop(), model.pop()),
            _ => {
                if let Some(t) = l.peek_mut() {
                    *t += 1;
                    *model.last_mut().unwrap() += 1;
                }
            }
        }
        assert_eq!((l.len, l.peek()), (model.len(), model.last()));
    }
    l.iter_mut().for_each(|x| *x *= 2);
    model.iter_mut().for_each(|x| *x *= 2);
    assert_eq!(
        l.iter().copied().collect::<Vec<_>>(),
        model.iter().rev().copied().collect::<Vec<_>>()
    );
    assert_eq!((&l).into_iter().count(), model.len());
    assert_eq!(
        l.into_iter().collect::<Vec<_>>(),
        model.into_iter().rev().collect::<Vec<_>>()
    );
    let mut big = List::new();
    for i in 0..1_000_000u32 {
        big.push(i);
    }
    drop(big); // would overflow the stack with the derived recursive Drop
}

fn main() {
    q4();
    println!("Q4: ok");
    q5();
    println!("Q5: ok");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_stack_queue_keeps_fifo_order_across_interleaved_pushes() {
        let mut q = Queue::new();
        q.push(1);
        q.push(2);
        assert_eq!(q.pop(), Some(1)); // pours [1, 2] into the outbox
        q.push(3); // lands in the inbox, behind 2
        assert_eq!(q.peek(), Some(&2));
        assert_eq!((q.pop(), q.pop(), q.pop()), (Some(2), Some(3), None));
        assert_eq!(q.len(), 0);
    }

    #[test]
    fn linked_stack_iterates_in_lifo_order_three_ways() {
        let mut l = List::new();
        for x in 1..=3 {
            l.push(x);
        }
        assert_eq!(l.iter().copied().collect::<Vec<_>>(), [3, 2, 1]);
        l.iter_mut().for_each(|x| *x *= 10);
        assert_eq!(l.into_iter().collect::<Vec<_>>(), [30, 20, 10]);
    }
}
