//! A lock-free stack on indices, with and without a tag, and the ABA problem made to happen on purpose.
//!
//! A Treiber stack pops by reading the head `A` and its next `B`, then compare-and-swapping the head from `A` to `B`. The
//! swap checks that the head is *still `A`*, not that nothing happened. If between the read and the swap another thread pops
//! `A` and `B`, then pushes `A` back, the head is `A` again, the swap succeeds, and the head becomes `B`: a node that is no
//! longer in the stack. That is ABA: the value looked unchanged and the world was not.
//!
//! The cure here is a tag. The head is one `u64`: the node index in the low 32 bits and a counter in the high 32 that every
//! successful change increments. The swap compares both, so a head that went `A`, `B`-gone, `A` again has a different tag and
//! the stale swap fails. With nodes in an array, the stack never frees memory, so the only hazard is this one.
//!
//! [`Stack::pop_begin`] and [`Stack::pop_commit`] split a pop in two so a test can run the interleaving in a fixed order.

use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};

pub const NIL: u32 = u32::MAX;

pub struct Stack {
    head: AtomicU64,
    next: Vec<AtomicU32>,
    tagged: bool,
}

/// What a half-finished pop has read.
#[derive(Clone, Copy, Debug)]
pub struct Snapshot {
    head: u64,
    next: u32,
}

fn pack(tag: u32, idx: u32) -> u64 {
    ((tag as u64) << 32) | idx as u64
}

impl Stack {
    /// A stack over `capacity` nodes, all outside it. `tagged` chooses whether the head carries a change counter.
    pub fn new(capacity: usize, tagged: bool) -> Stack {
        Stack { head: AtomicU64::new(pack(0, NIL)), next: (0..capacity).map(|_| AtomicU32::new(NIL)).collect(), tagged }
    }

    fn bump(&self, old: u64, idx: u32) -> u64 {
        if self.tagged {
            pack((old >> 32) as u32 + 1, idx)
        } else {
            pack(0, idx)
        }
    }

    pub fn push(&self, node: u32) {
        let mut head = self.head.load(Ordering::Relaxed);
        loop {
            self.next[node as usize].store(head as u32, Ordering::Relaxed);
            match self.head.compare_exchange_weak(head, self.bump(head, node), Ordering::Release, Ordering::Relaxed) {
                Ok(_) => return,
                Err(h) => head = h,
            }
        }
    }

    /// Reads the head and its successor without changing anything.
    pub fn pop_begin(&self) -> Option<Snapshot> {
        let head = self.head.load(Ordering::Acquire);
        let idx = head as u32;
        if idx == NIL {
            return None;
        }
        Some(Snapshot { head, next: self.next[idx as usize].load(Ordering::Relaxed) })
    }

    /// Tries to make the successor read by `pop_begin` the new head. Returns the popped node on success.
    pub fn pop_commit(&self, s: Snapshot) -> Option<u32> {
        self.head.compare_exchange(s.head, self.bump(s.head, s.next), Ordering::Acquire, Ordering::Relaxed).ok().map(|_| s.head as u32)
    }

    pub fn pop(&self) -> Option<u32> {
        loop {
            let s = self.pop_begin()?;
            if let Some(n) = self.pop_commit(s) {
                return Some(n);
            }
        }
    }

    /// The nodes from the head down, stopping at `limit` so that a cycle shows as a long list instead of hanging.
    pub fn contents(&self, limit: usize) -> Vec<u32> {
        let mut v = Vec::new();
        let mut cur = self.head.load(Ordering::Acquire) as u32;
        while cur != NIL && v.len() < limit {
            v.push(cur);
            cur = self.next[cur as usize].load(Ordering::Relaxed);
        }
        v
    }
}

/// The ABA interleaving, in a fixed order, on the stack A -> B -> C. Returns the stack's contents after the stale pop.
///
/// 1. Thread 1 begins a pop: it has read head A and next B.
/// 2. Thread 2 pops A, pops B, and pushes A back. The stack is now A -> C and B is gone.
/// 3. Thread 1 commits.
pub fn aba_scenario(tagged: bool) -> (bool, Vec<u32>) {
    let (a, b, c) = (0u32, 1u32, 2u32);
    let st = Stack::new(3, tagged);
    st.push(c);
    st.push(b);
    st.push(a);
    let snapshot = st.pop_begin().unwrap();
    assert_eq!(st.pop(), Some(a));
    assert_eq!(st.pop(), Some(b));
    st.push(a);
    let committed = st.pop_commit(snapshot).is_some();
    (committed, st.contents(10))
}

/// `nodes` nodes circulate between two stacks while `threads` threads each move `moves` of them. Afterwards every node
/// must be in exactly one stack. Returns the contents of both, with a cap that makes a cycle visible.
pub fn circulate(tagged: bool, nodes: usize, threads: usize, moves: usize) -> (Vec<u32>, Vec<u32>) {
    let (x, y) = (Stack::new(nodes, tagged), Stack::new(nodes, tagged));
    for n in 0..nodes as u32 {
        x.push(n);
    }
    std::thread::scope(|s| {
        for t in 0..threads {
            let (x, y) = (&x, &y);
            s.spawn(move || {
                let (from, to) = if t % 2 == 0 { (x, y) } else { (y, x) };
                for _ in 0..moves {
                    if let Some(n) = from.pop() {
                        to.push(n);
                    }
                    if let Some(n) = to.pop() {
                        from.push(n);
                    }
                }
            });
        }
    });
    (x.contents(nodes * 2), y.contents(nodes * 2))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn without_a_tag_the_stale_pop_succeeds_and_corrupts_the_stack() {
        let (committed, contents) = aba_scenario(false);
        assert!(committed, "the swap saw head A again and went ahead");
        // The head is now B, which thread 2 already popped; A and C are both unreachable.
        assert_eq!(contents, vec![1, 2]);
    }

    #[test]
    fn with_a_tag_the_stale_pop_fails_and_the_stack_is_intact() {
        let (committed, contents) = aba_scenario(true);
        assert!(!committed);
        assert_eq!(contents, vec![0, 2]);
    }

    #[test]
    fn single_threaded_push_pop_is_lifo() {
        let s = Stack::new(5, true);
        (0..5).for_each(|n| s.push(n));
        assert_eq!((0..5).map(|_| s.pop().unwrap()).collect::<Vec<_>>(), vec![4, 3, 2, 1, 0]);
        assert_eq!(s.pop(), None);
    }

    #[test]
    fn tagged_stacks_keep_every_node_exactly_once_under_threads() {
        for _ in 0..5 {
            let (x, y) = circulate(true, 64, 4, 200_000);
            let mut all: Vec<u32> = x.iter().chain(y.iter()).copied().collect();
            all.sort_unstable();
            assert_eq!(all, (0..64).collect::<Vec<_>>());
        }
    }
}
