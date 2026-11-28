//! RECIPE 4740 (interview): linked-list interview questions in Rust: the middle node, remove the n-th from the end, delete duplicates, partition, rotate.
//! LEVEL: intermediate
//! Use in: coding interviews (LeetCode-style `Option<Box<ListNode>>`), and any code that builds lists, stacks or deques by hand.   Run: cargo run --release --example linked_lists_one_pass_edits
//! COMMON USES: fast and slow pointers, a gap of n between two cursors, editing a list in place through `&mut Option<Box<_>>` slots.
#![allow(dead_code)]
//! Read: https://www.techinterview.org/post/3233460609/linked-list-interview-patterns/ , https://rust-unofficial.github.io/too-many-lists/ ,
//! https://dev.to/seanchen1991/implementing-an-lru-cache-in-rust-33pp , https://interviewing.io/rust-interview-questions , https://www.techinterviewhandbook.org/grind75
//! Part 2 of 6 of the linked-list questions. Before: linked_lists_in_rust.rs (Q1-Q5). Next: linked_lists_puzzles.rs (Q11-Q14).
//!
//! QUESTION BANK
//! Q6. Find the middle node of a list (second middle when even) in one pass. [Easy] [asked: very common]
//! Q7. Remove the n-th node from the end of a list. [Medium] [asked: very common]
//! Q8. Delete duplicates from a sorted list (keep one / remove all) and remove all nodes with value x. [Medium] [asked: common]
//! Q9. Partition a list around x, keeping relative order. [Medium] [asked: common]
//! Q10. Rotate a list to the right by k places. [Medium] [asked: common]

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
// Q6. Return the middle node's value of a list; for an even length return the SECOND middle. [1,2,3,4,5] -> 3 ; [1,2,3,4] -> 3.
// Approach: slow/fast pointers; fast moves 2 per step, slow 1; when fast runs out slow is in the middle. O(n) time, O(1) space, one pass.
// Rust wrinkle: both pointers are SHARED references (`Option<&ListNode>`, obtained with `as_deref()`), which may alias freely: two
// readers are fine. The problem only appears when one pointer must mutate (Q7), where we count first instead of using a lead pointer.
// Testing: length 1, 2 (second middle), odd/even. Mistake: `while fast.next != None && fast != None` order (null deref in C; here
// the `Option` forces you to handle it). Follow-ups: first middle for even lengths; split the list in two halves (needs `take()`).
// ---------------------------------------------------------------------------------------------------------------------
fn middle(head: &List) -> Option<i32> {
    let (mut slow, mut fast) = (head.as_deref(), head.as_deref());
    while let Some(f) = fast {
        match f.next.as_deref() {
            Some(f2) => {
                fast = f2.next.as_deref();
                slow = slow.unwrap().next.as_deref();
            }
            None => break,
        }
    }
    slow.map(|n| n.val)
}
fn q6() {
    assert_eq!(middle(&None), None);
    assert_eq!(middle(&from_vec(&[1, 2, 3, 4, 5])), Some(3));
    assert_eq!(middle(&from_vec(&[1, 2, 3, 4])), Some(3));
    let mut r = Rng(0x77);
    for _ in 0..2000 {
        let v = rand_vec(&mut r, 30, -9, 9);
        let want = if v.is_empty() {
            None
        } else {
            Some(v[v.len() / 2])
        };
        assert_eq!(middle(&from_vec(&v)), want);
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// Q7. Remove the n-th node from the END (1 <= n <= len) and return the head. [1,2,3,4,5], n=2 => [1,2,3,5].
// Classic approach: two pointers n apart, one pass. In safe Rust the lead pointer would be a shared `&` into the very list the trailing
// `&mut` cursor is rewriting, which the borrow checker rejects. So: pass 1 counts (shared borrow ends), pass 2 walks a `&mut` cursor
// to the slot before the victim. Still O(n) time, O(1) space; "one pass" is only a constant-factor claim, say so.
// Removing the head is not a special case with a slot cursor. Mistakes: n == len (head removal), n > len (return unchanged).
// Follow-ups: do it in one pass with an index-based or unsafe lead pointer; remove the middle node.
// ---------------------------------------------------------------------------------------------------------------------
fn remove_nth_from_end(mut head: List, n: usize) -> List {
    let len = count(&head);
    if n == 0 || n > len {
        return head;
    }
    let mut cur = &mut head;
    for _ in 0..len - n {
        cur = &mut cur.as_mut().unwrap().next;
    }
    let victim = cur.take();
    *cur = victim.and_then(|mut v| v.next.take());
    head
}
fn q7() {
    assert_eq!(
        to_vec(&remove_nth_from_end(from_vec(&[1, 2, 3, 4, 5]), 2)),
        vec![1, 2, 3, 5]
    );
    assert!(remove_nth_from_end(from_vec(&[1]), 1).is_none());
    let mut r = Rng(0xABCDEF);
    for _ in 0..2000 {
        let v = rand_vec(&mut r, 20, -9, 9);
        if v.is_empty() {
            continue;
        }
        let n = 1 + r.range(v.len());
        let mut o = v.clone();
        o.remove(v.len() - n);
        assert_eq!(to_vec(&remove_nth_from_end(from_vec(&v), n)), o);
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// Q8. (a) Sorted list: delete duplicates so each value appears once. (b) Delete ALL values that occur more than once. (c) Remove every
// node equal to x from an unsorted list.   (a) [1,1,2,3,3] => [1,2,3]   (b) => [2]   (c) [6,1,6,2], x=6 => [1,2]
// Approach: one pass with a tail slot (a, b) or a cursor that either unlinks the current node or steps over it (c). O(n) time, O(1) space.
// Rust wrinkle for (c): "unlink the node under the cursor" is `let nxt = cur.as_mut().unwrap().next.take(); *cur = nxt;`, because
// `match cur { Some(n) if .. => *cur = n.next.take() }` keeps `n` borrowed while assigning to `*cur`.
// Testing: duplicates at the head and the tail, all equal, none equal, negative values. Follow-up: unsorted list dedupe with a HashSet.
// ---------------------------------------------------------------------------------------------------------------------
fn dedup_sorted(head: List, keep_one: bool) -> List {
    let mut head = head;
    let mut out = None;
    let mut tail = &mut out;
    while let Some(mut n) = head {
        head = n.next.take();
        let mut dup = false;
        while head.as_ref().is_some_and(|h| h.val == n.val) {
            dup = true;
            let mut h = head.take().unwrap();
            head = h.next.take();
        }
        if keep_one || !dup {
            *tail = Some(n);
            tail = &mut tail.as_mut().unwrap().next;
        }
    }
    out
}
fn remove_elements(mut head: List, val: i32) -> List {
    let mut cur = &mut head;
    while cur.is_some() {
        if cur.as_ref().unwrap().val == val {
            let nxt = cur.as_mut().unwrap().next.take();
            *cur = nxt;
        } else {
            cur = &mut cur.as_mut().unwrap().next;
        }
    }
    head
}
fn q8() {
    assert_eq!(
        to_vec(&dedup_sorted(from_vec(&[1, 1, 2, 3, 3]), true)),
        vec![1, 2, 3]
    );
    assert_eq!(
        to_vec(&dedup_sorted(from_vec(&[1, 1, 2, 3, 3]), false)),
        vec![2]
    );
    let mut r = Rng(0x5151);
    for _ in 0..2000 {
        let mut v = rand_vec(&mut r, 20, -4, 4);
        v.sort();
        let mut once = v.clone();
        once.dedup();
        assert_eq!(to_vec(&dedup_sorted(from_vec(&v), true)), once);
        let uniq: Vec<i32> = v
            .iter()
            .copied()
            .filter(|x| v.iter().filter(|y| *y == x).count() == 1)
            .collect();
        assert_eq!(to_vec(&dedup_sorted(from_vec(&v), false)), uniq);
        let u = rand_vec(&mut r, 20, -3, 3);
        let x = r.int(-3, 3);
        let w: Vec<i32> = u.iter().copied().filter(|&e| e != x).collect();
        assert_eq!(to_vec(&remove_elements(from_vec(&u), x)), w);
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// Q9. Partition a list around x: all nodes < x before all nodes >= x, original relative order kept. [1,4,3,2,5,2], x=3 => [1,2,2,4,3,5].
// Approach: two output lists with two tail slots (`lt`, `ge`); walk the input detaching each node into one of them; finally hang the
// second list off the first one's slot. O(n) time, O(1) space, nodes reused.
// Rust wrinkle: two live `&mut` slots into two DIFFERENT locals (`lo`, `hi`) are fine; `*lt = hi` at the end is legal because `ge`
// is never used again (NLL), so moving `hi` is allowed.  Mistake: forgetting to terminate (cycle) in C; here `take()` guarantees it.
// Follow-ups: three-way partition (< x, == x, > x); quicksort on a linked list; do it stably vs unstably.
// ---------------------------------------------------------------------------------------------------------------------
fn partition(head: List, x: i32) -> List {
    let (mut lo, mut hi) = (None, None);
    let mut lt = &mut lo;
    let mut ge = &mut hi;
    let mut cur = head;
    while let Some(mut n) = cur {
        cur = n.next.take();
        if n.val < x {
            *lt = Some(n);
            lt = &mut lt.as_mut().unwrap().next;
        } else {
            *ge = Some(n);
            ge = &mut ge.as_mut().unwrap().next;
        }
    }
    *lt = hi;
    lo
}
fn q9() {
    assert_eq!(
        to_vec(&partition(from_vec(&[1, 4, 3, 2, 5, 2]), 3)),
        vec![1, 2, 2, 4, 3, 5]
    );
    let mut r = Rng(0x999);
    for _ in 0..2000 {
        let v = rand_vec(&mut r, 20, -5, 5);
        let x = r.int(-6, 6);
        let mut o: Vec<i32> = v.iter().copied().filter(|&e| e < x).collect();
        o.extend(v.iter().copied().filter(|&e| e >= x));
        assert_eq!(to_vec(&partition(from_vec(&v), x)), o);
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// Q10. Rotate a list to the right by k places (k may exceed the length). [1,2,3,4,5], k=2 => [4,5,1,2,3].
// Approach: len = count; k %= len; if 0 return; walk a slot cursor len-k steps, `take()` the suffix (it becomes the new head), append the
// old head list to the suffix's tail. O(n) time, O(1) space. Rust wrinkle: the cursor borrows `head`; after `cur.take()` we move `head`.
// Mistakes: k % len == 0 and len == 0 (division by zero!). Follow-ups: rotate left; rotate by making the list circular (needs Rc, Q15).
// ---------------------------------------------------------------------------------------------------------------------
fn rotate_right(mut head: List, k: usize) -> List {
    let len = count(&head);
    if len == 0 || k.is_multiple_of(len) {
        return head;
    }
    let k = k % len;
    let mut cur = &mut head;
    for _ in 0..len - k {
        cur = &mut cur.as_mut().unwrap().next;
    }
    let mut suffix = cur.take();
    *tail_slot(&mut suffix) = head;
    suffix
}
fn q10() {
    assert_eq!(
        to_vec(&rotate_right(from_vec(&[1, 2, 3, 4, 5]), 2)),
        vec![4, 5, 1, 2, 3]
    );
    assert!(rotate_right(None, 5).is_none());
    let mut r = Rng(0x1010);
    for _ in 0..2000 {
        let v = rand_vec(&mut r, 15, -9, 9);
        let k = r.range(40);
        let mut o = v.clone();
        if !o.is_empty() {
            let kk = k % o.len();
            o.rotate_right(kk);
        }
        assert_eq!(to_vec(&rotate_right(from_vec(&v), k)), o);
    }
}

fn main() {
    q6();
    println!("Q6: ok");
    q7();
    println!("Q7: ok");
    q8();
    println!("Q8: ok");
    q9();
    println!("Q9: ok");
    q10();
    println!("Q10: ok");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn middle_of_an_even_list_is_the_second_middle() {
        assert_eq!(middle(&from_vec(&[1, 2, 3, 4, 5])), Some(3));
        assert_eq!(middle(&from_vec(&[1, 2, 3, 4])), Some(3));
        assert_eq!(middle(&None), None);
    }

    #[test]
    fn rotate_takes_k_modulo_the_length() {
        assert_eq!(
            to_vec(&rotate_right(from_vec(&[1, 2, 3, 4, 5]), 2)),
            [4, 5, 1, 2, 3]
        );
        assert_eq!(
            to_vec(&rotate_right(from_vec(&[1, 2, 3, 4, 5]), 7)),
            [4, 5, 1, 2, 3]
        );
        assert_eq!(
            to_vec(&remove_nth_from_end(from_vec(&[1, 2, 3, 4, 5]), 2)),
            [1, 2, 3, 5]
        );
    }
}
