//! The heap model every collector shares. An object has a header (live flag, colour or mark, age, remembered bit,
//! refcount, forwarding slot), a type tag, a payload word and `NF` reference fields. Objects are addressed by `u32`
//! handles ([`Ref`]); a root-slot array plays the role of the stack.
//!
//! [`Heap`] is the one interface the mutator and the oracle see. [`Arena`] is the slot store three of the collectors
//! build on: a `Vec` of objects with an intrusive free list threaded through the dead ones.

pub type Ref = u32;
pub const NIL: Ref = u32::MAX;
pub const NF: usize = 3;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Color {
    White,
    Grey,
    Black,
}

/// Object header + body. One struct serves all collectors; each uses the header bits it needs.
#[derive(Clone, Debug)]
pub(crate) struct Obj {
    pub(crate) live: bool,
    pub(crate) color: Color, // mark bit (mark-sweep) or tri-colour (incremental)
    pub(crate) age: u8,      // survivals of minor collections (generational)
    pub(crate) remembered: bool,
    pub(crate) rc: u32,  // reference count (RC)
    pub(crate) fwd: Ref, // forwarding pointer (copying collectors)
    tag: u8,
    pub(crate) payload: u64,
    pub(crate) fields: [Ref; NF],
}

impl Obj {
    pub(crate) fn new(tag: u8, payload: u64) -> Obj {
        Obj {
            live: true,
            color: Color::White,
            age: 0,
            remembered: false,
            rc: 0,
            fwd: NIL,
            tag,
            payload,
            fields: [NIL; NF],
        }
    }
}

/// What the mutator/oracle may observe of an object.
#[derive(Clone, Copy, Debug)]
pub struct View {
    /// The type tag given at allocation.
    pub tag: u8,
    /// The payload word (unique per allocation in the checks, so a recycled slot is caught).
    pub payload: u64,
    /// The reference fields; [`NIL`] is an empty one.
    pub fields: [Ref; NF],
}

impl View {
    pub(crate) fn of(o: &Obj) -> View {
        View {
            tag: o.tag,
            payload: o.payload,
            fields: o.fields,
        }
    }
}

pub trait Heap {
    fn name(&self) -> &'static str;
    fn alloc(&mut self, tag: u8, payload: u64) -> Ref;
    /// None means the handle is dangling (freed or out of range): the bug every test hunts for.
    fn view(&self, r: Ref) -> Option<View>;
    /// Pointer store; this is where write barriers live.
    fn set_field(&mut self, r: Ref, i: usize, v: Ref);
    fn set_payload(&mut self, r: Ref, p: u64);
    /// Root stores go through the heap so RC can count them; tracing collectors just assign.
    fn set_root(&mut self, roots: &mut [Ref], slot: usize, v: Ref) {
        roots[slot] = v;
    }
    /// Called after every mutator operation; may run a bounded slice of GC work. True when a cycle just completed.
    fn tick(&mut self, roots: &mut [Ref]) -> bool;
    /// Finish any cycle in flight (no-op for stop-the-world collectors).
    fn settle(&mut self, _roots: &mut [Ref]) {}
    /// Stop-the-world full collection; afterwards live == reachable (RC: cyclic garbage reclaimed).
    fn collect(&mut self, roots: &mut [Ref]);
    fn live_objects(&self) -> usize;
    fn check_invariants(&self, roots: &[Ref]) -> Result<(), String>;
    fn pauses(&self) -> &[usize];
    /// Is the heap exactly the reachable set when `tick` reports completion?
    fn exact_after_tick(&self) -> bool {
        true
    }
    /// RC without a cycle collector keeps cyclic garbage forever.
    fn leaks_cycles(&self) -> bool {
        false
    }
}

// ---------- shared slot arena with an intrusive free list ----------
pub(crate) struct Arena {
    pub(crate) objs: Vec<Obj>,
    free_head: Ref,
    pub(crate) live: usize,
}

impl Arena {
    pub(crate) fn new() -> Arena {
        Arena {
            objs: Vec::new(),
            free_head: NIL,
            live: 0,
        }
    }
    /// Reuse the free-list head if any: allocation is O(1) pop, and recycled slots are why dangling handles matter.
    pub(crate) fn alloc(&mut self, o: Obj) -> Ref {
        self.live += 1;
        if self.free_head != NIL {
            let r = self.free_head;
            self.free_head = self.objs[r as usize].fields[0];
            self.objs[r as usize] = o;
            r
        } else {
            self.objs.push(o);
            (self.objs.len() - 1) as Ref
        }
    }
    pub(crate) fn free(&mut self, r: Ref) {
        let next = self.free_head;
        let o = &mut self.objs[r as usize];
        o.live = false;
        o.fields = [NIL; NF];
        o.fields[0] = next; // dead objects store the free-list link in their first field
        self.free_head = r;
        self.live -= 1;
    }
    pub(crate) fn get(&self, r: Ref) -> Option<&Obj> {
        self.objs.get(r as usize).filter(|o| o.live)
    }
    pub(crate) fn check(&self, roots: &[Ref]) -> Result<(), String> {
        let mut n = 0;
        let mut r = self.free_head;
        while r != NIL {
            let o = self
                .objs
                .get(r as usize)
                .ok_or("free list index out of range")?;
            if o.live {
                return Err("live object on the free list".into());
            }
            n += 1;
            if n > self.objs.len() {
                return Err("free list has a cycle".into());
            }
            r = o.fields[0];
        }
        if n + self.live != self.objs.len() {
            return Err(format!(
                "free {} + live {} != slots {}",
                n,
                self.live,
                self.objs.len()
            ));
        }
        let valid = |r: Ref| r == NIL || self.get(r).is_some();
        if !roots.iter().all(|&r| valid(r)) {
            return Err("dangling root".into());
        }
        if self
            .objs
            .iter()
            .filter(|o| o.live)
            .any(|o| !o.fields.iter().all(|&f| valid(f)))
        {
            return Err("live object points at a freed slot".into());
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn freed_slots_are_reused_last_in_first_out() {
        let mut a = Arena::new();
        let (x, y, _z) = (
            a.alloc(Obj::new(0, 1)),
            a.alloc(Obj::new(0, 2)),
            a.alloc(Obj::new(0, 3)),
        );
        a.free(x);
        a.free(y);
        assert_eq!(
            a.alloc(Obj::new(0, 4)),
            y,
            "the free list is a stack: the last slot freed comes back first"
        );
        assert_eq!(a.alloc(Obj::new(0, 5)), x);
        assert_eq!(a.live, 3);
        assert!(a.check(&[]).is_ok());
    }

    #[test]
    fn a_freed_handle_reads_as_dangling() {
        let mut a = Arena::new();
        let x = a.alloc(Obj::new(0, 1));
        a.free(x);
        assert!(a.get(x).is_none());
        assert_eq!(a.check(&[x]), Err("dangling root".to_string()));
        assert!(
            a.get(99).is_none(),
            "out of range is dangling too, not a panic"
        );
    }
}
