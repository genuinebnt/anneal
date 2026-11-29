//! Collector (d): GENERATIONAL, a nursery plus an old generation. Survivors age; reaching the promotion age copies them
//! to old space. A minor collection does not trace old objects, so an old-to-young pointer would be invisible: the
//! WRITE BARRIER records the old object in a REMEMBERED SET, and a minor collection treats that set as extra roots.

use crate::heap::{Arena, Color, Heap, NIL, Obj, Ref, View};

const OLD: Ref = 1 << 31; // old-space handles carry this bit (NIL is checked first everywhere)
pub(crate) fn is_old(r: Ref) -> bool {
    r != NIL && r & OLD != 0
}
fn is_young(r: Ref) -> bool {
    r != NIL && r & OLD == 0
}

pub struct Generational {
    nursery: Vec<Obj>,
    old: Arena,
    pub(crate) rset: Vec<Ref>,
    barrier: bool,
    nursery_cap: usize,
    promote_age: u8,
    old_trigger: usize,
    pauses: Vec<usize>,
    minors: usize,
    fulls: usize,
}

impl Generational {
    /// An empty nursery and old space. `barrier: false` stops recording old-to-young stores in the remembered set.
    pub fn new(barrier: bool) -> Self {
        Generational {
            nursery: Vec::new(),
            old: Arena::new(),
            rset: Vec::new(),
            barrier,
            nursery_cap: 64,
            promote_age: 2,
            old_trigger: 256,
            pauses: Vec::new(),
            minors: 0,
            fulls: 0,
        }
    }
    fn obj(&self, r: Ref) -> Option<&Obj> {
        if r == NIL {
            None
        } else if is_old(r) {
            self.old.get(r & !OLD)
        } else {
            self.nursery.get(r as usize)
        }
    }
    fn obj_mut(&mut self, r: Ref) -> &mut Obj {
        if is_old(r) {
            &mut self.old.objs[(r & !OLD) as usize]
        } else {
            &mut self.nursery[r as usize]
        }
    }
    /// Copy a nursery object to the survivor space (`to`) or promote it; old/NIL refs pass through unchanged.
    fn evac(&mut self, r: Ref, to: &mut Vec<Obj>, promoted: &mut Vec<Ref>, promote_age: u8) -> Ref {
        if !is_young(r) {
            return r;
        }
        let o = &mut self.nursery[r as usize];
        if o.fwd != NIL {
            return o.fwd;
        }
        let mut c = o.clone();
        c.fwd = NIL;
        c.age = c.age.saturating_add(1);
        let new = if c.age >= promote_age {
            c.remembered = false;
            let n = self.old.alloc(c) | OLD;
            promoted.push(n);
            n
        } else {
            to.push(c);
            (to.len() - 1) as Ref
        };
        self.nursery[r as usize].fwd = new;
        new
    }
    /// Minor collection: roots + remembered set are the only entry points into the nursery.
    pub(crate) fn minor(&mut self, roots: &mut [Ref], promote_age: u8) {
        let mut to: Vec<Obj> = Vec::new();
        let mut promoted: Vec<Ref> = Vec::new();
        let mut scanned = 0;
        for r in roots.iter_mut() {
            *r = self.evac(*r, &mut to, &mut promoted, promote_age);
        }
        for o in std::mem::take(&mut self.rset) {
            self.obj_mut(o).remembered = false;
            promoted.push(o); // scan remembered old objects like freshly promoted ones
        }
        let mut new_rset = Vec::new();
        let mut scan = 0;
        loop {
            if scan < to.len() {
                let mut fs = to[scan].fields;
                for f in fs.iter_mut() {
                    *f = self.evac(*f, &mut to, &mut promoted, promote_age);
                }
                to[scan].fields = fs;
                scan += 1;
            } else if let Some(o) = promoted.pop() {
                let mut fs = self.obj(o).expect("old object").fields;
                for f in fs.iter_mut() {
                    *f = self.evac(*f, &mut to, &mut promoted, promote_age);
                }
                let ob = self.obj_mut(o);
                ob.fields = fs;
                // An old object that still points at a surviving young object must stay remembered.
                if fs.iter().any(|&f| is_young(f)) && !ob.remembered {
                    ob.remembered = true;
                    new_rset.push(o);
                }
            } else {
                break;
            }
            scanned += 1;
        }
        self.nursery = to;
        self.rset = new_rset;
        self.minors += 1;
        self.pauses.push(scanned);
    }
    /// Full collection: promote everything, then mark-sweep the old space.
    fn full(&mut self, roots: &mut [Ref]) {
        self.minor(roots, 0);
        let mut stack: Vec<Ref> = Vec::new();
        for &r in roots.iter() {
            self.mark_old(r, &mut stack);
        }
        let mut marked = 0;
        while let Some(r) = stack.pop() {
            marked += 1;
            for f in self.obj(r).expect("marked").fields {
                self.mark_old(f, &mut stack);
            }
        }
        for i in 0..self.old.objs.len() {
            let o = &mut self.old.objs[i];
            if o.live && o.color == Color::Black {
                o.color = Color::White;
            } else if o.live {
                self.old.free(i as Ref);
            }
        }
        self.fulls += 1;
        self.old_trigger = (self.old.live * 2).max(256);
        self.pauses.push(marked + self.old.objs.len());
    }
    fn mark_old(&mut self, r: Ref, stack: &mut Vec<Ref>) {
        if is_old(r) && self.obj(r).is_some_and(|o| o.color == Color::White) {
            self.obj_mut(r).color = Color::Black;
            stack.push(r);
        }
    }
}

impl Heap for Generational {
    fn name(&self) -> &'static str {
        if self.barrier {
            "generational+rset"
        } else {
            "generational NO barrier"
        }
    }
    fn alloc(&mut self, tag: u8, payload: u64) -> Ref {
        self.nursery.push(Obj::new(tag, payload));
        (self.nursery.len() - 1) as Ref
    }
    fn view(&self, r: Ref) -> Option<View> {
        self.obj(r).map(View::of)
    }
    fn set_field(&mut self, r: Ref, i: usize, v: Ref) {
        let record = self.barrier && is_old(r) && is_young(v);
        let o = self.obj_mut(r);
        o.fields[i] = v;
        if record && !o.remembered {
            o.remembered = true; // remembered-set write barrier: old object now holds a young pointer
            self.rset.push(r);
        }
    }
    fn set_payload(&mut self, r: Ref, p: u64) {
        self.obj_mut(r).payload = p;
    }
    fn tick(&mut self, roots: &mut [Ref]) -> bool {
        if self.nursery.len() < self.nursery_cap {
            return false;
        }
        self.minor(roots, self.promote_age);
        if self.old.live >= self.old_trigger {
            self.full(roots);
        }
        true
    }
    fn collect(&mut self, roots: &mut [Ref]) {
        self.full(roots);
    }
    fn live_objects(&self) -> usize {
        self.nursery.len() + self.old.live
    }
    fn check_invariants(&self, roots: &[Ref]) -> Result<(), String> {
        let valid = |r: Ref| r == NIL || self.obj(r).is_some();
        if !roots.iter().all(|&r| valid(r)) {
            return Err("dangling root".into());
        }
        let all = self
            .nursery
            .iter()
            .chain(self.old.objs.iter().filter(|o| o.live));
        if all.clone().any(|o| !o.fields.iter().all(|&f| valid(f))) {
            return Err("dangling field".into());
        }
        // The generational invariant: every old object holding a young pointer is in the remembered set.
        for o in self.old.objs.iter().filter(|o| o.live) {
            if o.fields.iter().any(|&f| is_young(f)) && !o.remembered {
                return Err("old->young pointer missing from remembered set".into());
            }
        }
        if self
            .rset
            .iter()
            .any(|&r| !self.obj(r).is_some_and(|o| o.remembered))
        {
            return Err("remembered set entry without flag".into());
        }
        Ok(())
    }
    fn pauses(&self) -> &[usize] {
        &self.pauses
    }
    fn exact_after_tick(&self) -> bool {
        false // minor collections never look at old garbage
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_survivor_is_promoted_on_its_second_minor_collection() {
        let mut g = Generational::new(true);
        let mut roots = [g.alloc(0, 1)];
        assert!(is_young(roots[0]));
        g.minor(&mut roots, 2);
        assert!(is_young(roots[0]), "one survival: still in the nursery");
        g.minor(&mut roots, 2);
        assert!(is_old(roots[0]), "two survivals: promoted");
        assert_eq!(g.view(roots[0]).map(|v| v.payload), Some(1));
    }

    #[test]
    fn nil_is_neither_old_nor_young() {
        assert!(!is_old(NIL) && !is_young(NIL));
    }

    #[test]
    fn only_old_to_young_stores_enter_the_remembered_set() {
        let mut g = Generational::new(true);
        let mut roots = [g.alloc(0, 1), NIL];
        g.minor(&mut roots, 1);
        assert!(is_old(roots[0]));
        let young = g.alloc(0, 2);
        g.set_field(young, 0, roots[0]);
        assert!(
            g.rset.is_empty(),
            "young -> old needs no record: minor collections trace the nursery"
        );
        g.set_field(roots[0], 0, young);
        assert_eq!(g.rset, [roots[0]]);
    }
}
