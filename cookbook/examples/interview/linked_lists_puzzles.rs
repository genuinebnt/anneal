//! RECIPE 4741 (interview): linked-list interview puzzles in Rust: palindrome in O(1) space, add two numbers, odd-even grouping, where two lists meet.
//! LEVEL: intermediate
//! Use in: coding interviews (LeetCode-style `Option<Box<ListNode>>`), and any code that builds lists, stacks or deques by hand.   Run: cargo run --release --example linked_lists_puzzles
//! COMMON USES: reversing half a list and putting it back, digit-by-digit arithmetic with a carry, shared tails with `Rc::ptr_eq`.
#![allow(dead_code)]
//! Read: https://www.techinterview.org/post/3233460609/linked-list-interview-patterns/ , https://rust-unofficial.github.io/too-many-lists/ ,
//! https://dev.to/seanchen1991/implementing-an-lru-cache-in-rust-33pp , https://interviewing.io/rust-interview-questions , https://www.techinterviewhandbook.org/grind75
//! Part 3 of 6 of the linked-list questions. Before: linked_lists_one_pass_edits.rs (Q6-Q10). Next: linked_lists_shapes_beyond_box.rs (Q15-Q17).
//!
//! QUESTION BANK
//! Q11. Is a linked list a palindrome? O(n) time, O(1) extra space. [Easy] [asked: very common]
//! Q12. Add two numbers stored as reversed-digit lists. [Medium] [asked: very common]
//! Q13. Group the odd-indexed nodes together followed by the even-indexed nodes. [Medium] [asked: occasional]
//! Q14. Find the node where two lists intersect (shared tail). [Easy] [asked: common]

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
fn count(l: &List) -> usize {
    let (mut c, mut cur) = (0, l.as_deref());
    while let Some(n) = cur {
        c += 1;
        cur = n.next.as_deref();
    }
    c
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
// Borrowed from Q1 (linked_lists_in_rust.rs), where it is explained: `reverse`.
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

// ---------------------------------------------------------------------------------------------------------------------
// Q11. Is the list a palindrome? Constraint: O(n) time and O(1) extra space. [1,2,2,1] -> true, [1,2] -> false.
// Brute force: copy into a Vec and compare with its reverse (O(n) space; fine to mention first, then improve).
// Optimal: split after the first ceil(n/2) nodes, reverse the second half in place (Q1), compare pairwise, then RE-reverse and re-attach so
// the caller's list is unchanged (interviewers love this "restore" step). Rust wrinkle: take ownership with `head.take()`, work on
// the owned list, put it back with `*head = owned` (a `&mut List` parameter, so the list is restored for the caller).
// Mistakes: forgetting to restore; odd lengths (the middle stays in the first half, zip stops at the shorter side). Follow-up: recursion.
// ---------------------------------------------------------------------------------------------------------------------
fn is_palindrome(head: &mut List) -> bool {
    let n = count(head);
    if n < 2 {
        return true;
    }
    let mut owned = head.take();
    let mut cur = &mut owned;
    for _ in 0..n.div_ceil(2) {
        cur = &mut cur.as_mut().unwrap().next;
    }
    let second = reverse(cur.take());
    let mut ok = true;
    {
        let (mut a, mut b) = (owned.as_deref(), second.as_deref());
        while let (Some(x), Some(y)) = (a, b) {
            if x.val != y.val {
                ok = false;
                break;
            }
            a = x.next.as_deref();
            b = y.next.as_deref();
        }
    }
    let restored = reverse(second);
    *tail_slot(&mut owned) = restored;
    *head = owned;
    ok
}
fn q11() {
    assert!(is_palindrome(&mut from_vec(&[1, 2, 2, 1])));
    assert!(!is_palindrome(&mut from_vec(&[1, 2])));
    let mut r = Rng(0x1111);
    for _ in 0..2000 {
        let mut v = rand_vec(&mut r, 9, 0, 2);
        if r.range(2) == 0 {
            let mut m = v.clone();
            if r.range(2) == 0 {
                m.push(r.int(0, 2));
            }
            m.extend(v.iter().rev());
            v = m;
        }
        let want = v.iter().eq(v.iter().rev());
        let mut l = from_vec(&v);
        assert_eq!(is_palindrome(&mut l), want);
        assert_eq!(to_vec(&l), v, "list must be restored");
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// Q12. Two non-negative numbers are stored as lists of digits in REVERSE order ([2,4,3] = 342). Return their sum in the same form.
// 342 + 465 = 807 => [7,0,8]. Lists may differ in length; there may be a final carry.
// Approach: walk both with shared refs, carry = sum / 10, append with a tail slot. O(max(n,m)) time, O(1) extra (output aside).
// Rust wrinkle: `Option<&ListNode>` cursors advance independently with `if let Some(n) = x { s += n.val; x = n.next.as_deref(); }`; the
// result is built with a tail slot. Mistakes: dropping the last carry; treating a missing node as an error rather than 0.
// Follow-ups: digits stored in FORWARD order (reverse first, or use a stack); numbers too large for u128 (that is the point of the question).
// ---------------------------------------------------------------------------------------------------------------------
fn add_two(a: &List, b: &List) -> List {
    let (mut x, mut y) = (a.as_deref(), b.as_deref());
    let mut carry = 0;
    let mut out = None;
    let mut tail = &mut out;
    while x.is_some() || y.is_some() || carry > 0 {
        let mut s = carry;
        if let Some(n) = x {
            s += n.val;
            x = n.next.as_deref();
        }
        if let Some(n) = y {
            s += n.val;
            y = n.next.as_deref();
        }
        carry = s / 10;
        *tail = Some(Box::new(ListNode {
            val: s % 10,
            next: None,
        }));
        tail = &mut tail.as_mut().unwrap().next;
    }
    out
}
fn q12() {
    assert_eq!(
        to_vec(&add_two(&from_vec(&[2, 4, 3]), &from_vec(&[5, 6, 4]))),
        vec![7, 0, 8]
    );
    assert_eq!(
        to_vec(&add_two(&from_vec(&[9, 9]), &from_vec(&[1]))),
        vec![0, 0, 1]
    );
    assert_eq!(to_vec(&add_two(&None, &None)), Vec::<i32>::new());
    let mut r = Rng(0x1212);
    let num = |d: &[i32]| d.iter().rev().fold(0u128, |a, &x| a * 10 + x as u128);
    for _ in 0..2000 {
        let (x, y) = (rand_vec(&mut r, 18, 0, 9), rand_vec(&mut r, 18, 0, 9));
        let sum = num(&x) + num(&y);
        let got = to_vec(&add_two(&from_vec(&x), &from_vec(&y)));
        assert_eq!(num(&got), sum);
        assert!(got.iter().all(|d| (0..=9).contains(d)));
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// Q13. Group all nodes at odd INDICES (1st, 3rd, ...) first, then the even ones, keeping order inside each group, O(1) extra space.
// [1,2,3,4,5] => [1,3,5,2,4]. Approach: two tail slots, alternate by a parity counter, concatenate. O(n) time, O(1) space.
// Rust wrinkle: same two-slot trick as partition (Q9); the C solution's `odd.next = even.next` pointer juggling disappears.
// Mistake: confusing index parity with VALUE parity. Follow-up: group by value parity (that is Q9 with a predicate).
// ---------------------------------------------------------------------------------------------------------------------
fn odd_even(head: List) -> List {
    let (mut odd, mut even) = (None, None);
    let mut ot = &mut odd;
    let mut et = &mut even;
    let mut cur = head;
    let mut i = 0;
    while let Some(mut n) = cur {
        cur = n.next.take();
        if i % 2 == 0 {
            *ot = Some(n);
            ot = &mut ot.as_mut().unwrap().next;
        } else {
            *et = Some(n);
            et = &mut et.as_mut().unwrap().next;
        }
        i += 1;
    }
    *ot = even;
    odd
}
fn q13() {
    assert_eq!(
        to_vec(&odd_even(from_vec(&[1, 2, 3, 4, 5]))),
        vec![1, 3, 5, 2, 4]
    );
    let mut r = Rng(0x1313);
    for _ in 0..2000 {
        let v = rand_vec(&mut r, 20, -9, 9);
        let mut o: Vec<i32> = v.iter().copied().step_by(2).collect();
        o.extend(v.iter().copied().skip(1).step_by(2));
        assert_eq!(to_vec(&odd_even(from_vec(&v))), o);
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// Q14. Two singly linked lists may share a common tail (same NODES, not equal values). Return the first shared node or None.
// Approach: walk pa over A then B, pb over B then A; both travel len(A)+len(B) so they meet at the intersection (or both reach None
// together). O(n+m) time, O(1) space. Brute force: compare every pair with pointer equality, O(n*m); a HashSet of node addresses, O(n) space.
// Rust wrinkle: `Box` is UNIQUE ownership, so two lists can never share a node: with Box this question cannot even be posed. The
// representation must be `Option<Rc<Node>>`, and "same node" is `Rc::ptr_eq`, not `==` on values. Cloning an Rc is a refcount bump.
// Mistakes: comparing `val`s; infinite loop when there is no intersection (the None == None exit handles it).
// Follow-ups: also find the intersection after unequal lengths by advancing the longer list first; detect intersection with a cycle.
// ---------------------------------------------------------------------------------------------------------------------
struct SNode {
    val: i32,
    next: Option<Rc<SNode>>,
}
type SList = Option<Rc<SNode>>;
fn shared_from(v: &[i32], tail: SList) -> SList {
    let mut head = tail;
    for &x in v.iter().rev() {
        head = Some(Rc::new(SNode { val: x, next: head }));
    }
    head
}
fn same(a: &SList, b: &SList) -> bool {
    match (a, b) {
        (None, None) => true,
        (Some(x), Some(y)) => Rc::ptr_eq(x, y),
        _ => false,
    }
}
fn intersection(a: &SList, b: &SList) -> SList {
    let (mut pa, mut pb) = (a.clone(), b.clone());
    while !same(&pa, &pb) {
        pa = match pa {
            Some(n) => n.next.clone(),
            None => b.clone(),
        };
        pb = match pb {
            Some(n) => n.next.clone(),
            None => a.clone(),
        };
    }
    pa
}
fn intersection_brute(a: &SList, b: &SList) -> SList {
    let mut x = a.clone();
    while let Some(nx) = x {
        let mut y = b.clone();
        while let Some(ny) = y {
            if Rc::ptr_eq(&nx, &ny) {
                return Some(nx);
            }
            y = ny.next.clone();
        }
        x = nx.next.clone();
    }
    None
}
fn q14() {
    let mut r = Rng(0x1414);
    for _ in 0..2000 {
        let common = shared_from(&rand_vec(&mut r, 6, 0, 3), None);
        let a = shared_from(&rand_vec(&mut r, 6, 0, 3), common.clone());
        let b = shared_from(&rand_vec(&mut r, 6, 0, 3), common.clone());
        let got = intersection(&a, &b);
        assert!(same(&got, &common), "meets at the first shared node");
        assert!(same(&got, &intersection_brute(&a, &b)));
        // equal values but DIFFERENT nodes never intersect
        let c = shared_from(&[1, 2, 3], None);
        let d = shared_from(&[1, 2, 3], None);
        assert!(intersection(&c, &d).is_none());
    }
    let t = shared_from(&[9], None);
    assert_eq!(Rc::strong_count(t.as_ref().unwrap()), 1);
    let (_a, _b) = (shared_from(&[1], t.clone()), shared_from(&[2], t.clone()));
    assert_eq!(
        Rc::strong_count(t.as_ref().unwrap()),
        3,
        "tail owned by t, a's node and b's node"
    );
}

fn main() {
    q11();
    println!("Q11: ok");
    q12();
    println!("Q12: ok");
    q13();
    println!("Q13: ok");
    q14();
    println!("Q14: ok");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn palindrome_check_puts_the_list_back() {
        let mut l = from_vec(&[1, 2, 2, 1]);
        assert!(is_palindrome(&mut l));
        assert_eq!(to_vec(&l), [1, 2, 2, 1]);
        assert!(!is_palindrome(&mut from_vec(&[1, 2])));
    }

    #[test]
    fn add_two_carries_into_a_new_digit() {
        assert_eq!(
            to_vec(&add_two(&from_vec(&[2, 4, 3]), &from_vec(&[5, 6, 4]))),
            [7, 0, 8]
        );
        assert_eq!(
            to_vec(&add_two(&from_vec(&[9, 9]), &from_vec(&[1]))),
            [0, 0, 1]
        );
        assert_eq!(
            to_vec(&odd_even(from_vec(&[1, 2, 3, 4, 5]))),
            [1, 3, 5, 2, 4]
        );
    }
}
