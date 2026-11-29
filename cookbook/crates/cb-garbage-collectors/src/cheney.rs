//! Collector (c): CHENEY SEMISPACE COPYING. Evacuate the roots into to-space, then a scan pointer chases the copy
//! frontier: a BFS queue that lives inside to-space itself. FORWARDING pointers keep sharing and cycles intact. The
//! output is compacted, allocation is a bump, and dead objects cost nothing: the work is proportional to live data.

use crate::heap::{Heap, NIL, Obj, Ref, View};

pub struct Cheney {
    space: Vec<Obj>,
    trigger: usize,
    pauses: Vec<usize>,
}

/// Copy `r` to to-space unless already copied; either way return its new address.
fn forward(from: &mut [Obj], r: Ref, to: &mut Vec<Obj>) -> Ref {
    let o = &mut from[r as usize];
    if o.fwd != NIL {
        return o.fwd; // already evacuated: this is what preserves sharing and cycles
    }
    let mut c = o.clone();
    c.fwd = NIL;
    to.push(c);
    let new = (to.len() - 1) as Ref;
    o.fwd = new;
    new
}

impl Cheney {
    /// An empty semispace heap.
    pub fn new() -> Self {
        Cheney {
            space: Vec::new(),
            trigger: 128,
            pauses: Vec::new(),
        }
    }
}

impl Default for Cheney {
    fn default() -> Self {
        Self::new()
    }
}

impl Heap for Cheney {
    fn name(&self) -> &'static str {
        "cheney-copying"
    }
    fn alloc(&mut self, tag: u8, payload: u64) -> Ref {
        self.space.push(Obj::new(tag, payload)); // bump allocation
        (self.space.len() - 1) as Ref
    }
    fn view(&self, r: Ref) -> Option<View> {
        self.space.get(r as usize).map(View::of)
    }
    fn set_field(&mut self, r: Ref, i: usize, v: Ref) {
        self.space[r as usize].fields[i] = v;
    }
    fn set_payload(&mut self, r: Ref, p: u64) {
        self.space[r as usize].payload = p;
    }
    fn tick(&mut self, roots: &mut [Ref]) -> bool {
        if self.space.len() < self.trigger {
            return false;
        }
        self.collect(roots);
        true
    }
    fn collect(&mut self, roots: &mut [Ref]) {
        let mut to: Vec<Obj> = Vec::with_capacity(self.space.len() / 2);
        for r in roots.iter_mut() {
            if *r != NIL {
                *r = forward(&mut self.space, *r, &mut to);
            }
        }
        // `scan` chases `to.len()`: everything below scan is fully updated, above it holds old-space pointers.
        let mut scan = 0;
        while scan < to.len() {
            let mut fs = to[scan].fields;
            for f in fs.iter_mut() {
                if *f != NIL {
                    *f = forward(&mut self.space, *f, &mut to);
                }
            }
            to[scan].fields = fs;
            scan += 1;
        }
        self.pauses.push(to.len()); // work is proportional to live data only
        self.space = to; // flip: the old space is dropped wholesale
        self.trigger = (self.space.len() * 2).max(128);
    }
    fn live_objects(&self) -> usize {
        self.space.len()
    }
    fn check_invariants(&self, roots: &[Ref]) -> Result<(), String> {
        let n = self.space.len() as Ref;
        if roots.iter().any(|&r| r != NIL && r >= n) {
            return Err("root outside the space".into());
        }
        if self
            .space
            .iter()
            .any(|o| o.fwd != NIL || o.fields.iter().any(|&f| f != NIL && f >= n))
        {
            return Err("stale forwarding pointer or out-of-space field".into());
        }
        Ok(())
    }
    fn pauses(&self) -> &[usize] {
        &self.pauses
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn forwarding_keeps_one_copy_of_a_shared_object() {
        let mut h = Cheney::new();
        let _garbage = h.alloc(9, 0);
        let s = h.alloc(1, 7);
        let mut roots = [s, s];
        h.collect(&mut roots);
        assert_eq!(
            roots,
            [0, 0],
            "both roots point at the same, single copy at the start of to-space"
        );
        assert_eq!(h.live_objects(), 1);
        assert_eq!(h.view(0).map(|v| v.payload), Some(7));
    }

    #[test]
    fn copying_is_breadth_first_from_the_roots() {
        let mut h = Cheney::new();
        let (a, b, c) = (h.alloc(0, 1), h.alloc(0, 2), h.alloc(0, 3));
        h.set_field(c, 0, b);
        h.set_field(c, 1, a);
        let mut roots = [c];
        h.collect(&mut roots);
        let order: Vec<u64> = (0..3).map(|r| h.view(r).unwrap().payload).collect();
        assert_eq!(order, [3, 2, 1], "root first, then its fields in order");
    }
}
