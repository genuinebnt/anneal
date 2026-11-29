//! RECIPE 4743 (interview): linked-list interview questions in Rust: why dropping a long Box list overflows the stack, and a generic linked stack with three iterators.
//! LEVEL: intermediate
//! Use in: coding interviews (LeetCode-style `Option<Box<ListNode>>`), and any code that builds lists, stacks or deques by hand.   Run: cargo run --release --example linked_lists_stack_and_drop
//! COMMON USES: iterative Drop for recursive types, undo stacks, writing iter / iter_mut / into_iter for your own collection.
#![allow(dead_code)]
//! Read: https://www.techinterview.org/post/3233460609/linked-list-interview-patterns/ , https://rust-unofficial.github.io/too-many-lists/ ,
//! https://dev.to/seanchen1991/implementing-an-lru-cache-in-rust-33pp , https://interviewing.io/rust-interview-questions , https://www.techinterviewhandbook.org/grind75
//! Part 5 of 6 of the linked-list questions. Before: linked_lists_shapes_beyond_box.rs (Q15-Q17). Next: linked_lists_with_back_pointers.rs (Q20-Q21).
//!
//! QUESTION BANK
//! Q18. Why does dropping a 1,000,000-node Box list overflow the stack, and how do you fix it? [Medium] [asked: common]
//! Q19. Implement a generic singly linked stack with push/pop/peek/iter/iter_mut/into_iter. [Medium] [asked: very common]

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

// ---------------------------------------------------------------------------------------------------------------------
// Q18. `let list = from_vec(&(0..1_000_000)...)` then the list goes out of scope: the program SEGFAULTS (stack overflow). Why? Fix it.
// Cause: the compiler-generated drop glue for `Option<Box<ListNode>>` drops `next` INSIDE dropping the node: drop(node1) calls
// drop(node2) calls drop(node3) ... one stack frame per node (~ dozens of bytes each) => 1M frames > 8 MB main stack (2 MB for a spawned thread).
// It is not catchable (stack overflow aborts), so this recipe does not run the naive version; it PROVES THE FIX instead.
// Fix: implement `Drop` for the node (see the impl near the top): repeatedly `take()` the next pointer so every node is dropped with
// an empty `next` (O(1) depth). Total O(n) time, O(1) stack. Same rule applies to trees: a degenerate tree drops recursively (see
// binary_trees_in_rust); the cure there is an explicit Vec stack of boxes.
// Related recursion hazards: derived Clone / Debug / PartialEq on a long list are recursive too (so is `reverse_rec` above), and a naive
// recursive `to_vec`. Testing: we run a 1,000,000-node build + sum + drop on a thread with only a 256 KiB stack, which would not even fit
// 10,000 recursive drop frames.
// Mistake: `impl Drop` + destructuring move (`let ListNode { next, .. } = *boxed`) does not compile (E0509): use `take()`.
// Follow-ups: how does `std::collections::LinkedList` avoid this? (its Drop pops nodes in a loop); drop order of fields.
// ---------------------------------------------------------------------------------------------------------------------
fn q18() {
    let handle = std::thread::Builder::new()
        .stack_size(256 * 1024)
        .spawn(|| {
            let n = 1_000_000usize;
            let mut head: List = None;
            for i in (0..n).rev() {
                head = Some(Box::new(ListNode {
                    val: (i % 7) as i32,
                    next: head,
                }));
            }
            let (mut sum, mut cur) = (0u64, head.as_deref());
            while let Some(x) = cur {
                sum += x.val as u64;
                cur = x.next.as_deref();
            }
            drop(head); // 1,000,000 nodes freed with O(1) stack
            sum
        })
        .unwrap();
    let expect: u64 = (0..1_000_000u64).map(|i| i % 7).sum();
    assert_eq!(
        handle.join().expect("iterative drop must not overflow"),
        expect
    );
}

// ---------------------------------------------------------------------------------------------------------------------
// Q19. Implement a generic singly linked STACK (too-many-lists "second list"): push, pop, peek, peek_mut, iter, iter_mut, into_iter.
// O(1) push/pop/peek. Rust wrinkles, in one place:
//   * `type Link<T> = Option<Box<Node<T>>>`; `pop` is `self.head.take().map(|n| { self.head = n.next; n.elem })`.
//   * `peek` is `self.head.as_ref().map(|n| &n.elem)`; `peek_mut` uses `as_mut()`.
//   * `Iter<'a, T>` holds `Option<&'a Node<T>>` and advances with `as_deref()`.
//   * `IterMut<'a, T>` holds `Option<&'a mut Node<T>>`; it MUST `take()` it (a `&mut` cannot be copied) and advance with `as_deref_mut()`.
//   * `IntoIter<T>(Stack<T>)` just calls `pop`.   * `Drop` is iterative (Q18).
// Interviewer is testing: ownership vs borrowing in each accessor, lifetimes on iterators, `Option::take`, why `peek` returns `Option<&T>`.
// Mistakes: `self.head.map(..)` (moves out of a borrow: needs take()), recursive Drop. Follow-ups: queue with a tail pointer (needs unsafe or Rc);
// a persistent (shared-tail) list with Rc; why is a Vec-backed stack usually faster? (cache locality, no allocation per push).
// ---------------------------------------------------------------------------------------------------------------------
type Link<T> = Option<Box<Node<T>>>;
struct Node<T> {
    elem: T,
    next: Link<T>,
}
pub struct Stack<T> {
    head: Link<T>,
    len: usize,
}
impl<T> Default for Stack<T> {
    fn default() -> Self {
        Self::new()
    }
}
impl<T> Stack<T> {
    pub fn new() -> Self {
        Stack { head: None, len: 0 }
    }
    pub fn push(&mut self, elem: T) {
        let n = Box::new(Node {
            elem,
            next: self.head.take(),
        });
        self.head = Some(n);
        self.len += 1;
    }
    pub fn pop(&mut self) -> Option<T> {
        self.head.take().map(|n| {
            self.head = n.next;
            self.len -= 1;
            n.elem
        })
    }
    pub fn peek(&self) -> Option<&T> {
        self.head.as_ref().map(|n| &n.elem)
    }
    pub fn peek_mut(&mut self) -> Option<&mut T> {
        self.head.as_mut().map(|n| &mut n.elem)
    }
    pub fn len(&self) -> usize {
        self.len
    }
    pub fn is_empty(&self) -> bool {
        self.head.is_none()
    }
    pub fn iter(&self) -> Iter<'_, T> {
        Iter {
            next: self.head.as_deref(),
        }
    }
    pub fn iter_mut(&mut self) -> IterMut<'_, T> {
        IterMut {
            next: self.head.as_deref_mut(),
        }
    }
}
impl<T> Drop for Stack<T> {
    fn drop(&mut self) {
        let mut cur = self.head.take();
        while let Some(mut n) = cur {
            cur = n.next.take();
        }
    }
}
pub struct Iter<'a, T> {
    next: Option<&'a Node<T>>,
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
pub struct IterMut<'a, T> {
    next: Option<&'a mut Node<T>>,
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
pub struct IntoIter<T>(Stack<T>);
impl<T> Iterator for IntoIter<T> {
    type Item = T;
    fn next(&mut self) -> Option<T> {
        self.0.pop()
    }
}
impl<T> IntoIterator for Stack<T> {
    type Item = T;
    type IntoIter = IntoIter<T>;
    fn into_iter(self) -> IntoIter<T> {
        IntoIter(self)
    }
}
fn q19() {
    let mut s: Stack<String> = Stack::new();
    assert!(s.pop().is_none() && s.peek().is_none());
    let mut model: Vec<String> = Vec::new();
    let mut r = Rng(0x1919);
    for step in 0..4000 {
        match r.range(5) {
            0 | 1 => {
                let v = format!("v{step}");
                s.push(v.clone());
                model.push(v);
            }
            2 => assert_eq!(s.pop(), model.pop()),
            3 => {
                assert_eq!(s.peek(), model.last());
                if let Some(t) = s.peek_mut() {
                    t.push('!');
                    model.last_mut().unwrap().push('!');
                }
            }
            _ => {
                for e in s.iter_mut() {
                    e.push('.');
                }
                for e in model.iter_mut() {
                    e.push('.');
                }
                assert!(s.iter().eq(model.iter().rev()));
            }
        }
        assert_eq!(s.len(), model.len());
    }
    let drained: Vec<String> = s.into_iter().collect();
    let want: Vec<String> = model.into_iter().rev().collect();
    assert_eq!(drained, want);
    let mut big = Stack::new();
    for i in 0..1_000_000u32 {
        big.push(i);
    }
    assert_eq!(big.iter().count(), 1_000_000);
}

fn main() {
    q18();
    println!("Q18: ok");
    q19();
    println!("Q19: ok");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stack_is_last_in_first_out_through_every_iterator() {
        let mut s = Stack::new();
        for x in 1..=3 {
            s.push(x);
        }
        assert_eq!(s.peek(), Some(&3));
        for x in s.iter_mut() {
            *x *= 10;
        }
        assert_eq!(s.iter().copied().collect::<Vec<_>>(), [30, 20, 10]);
        assert_eq!(s.pop(), Some(30));
        assert_eq!(s.into_iter().collect::<Vec<_>>(), [20, 10]);
    }
}
