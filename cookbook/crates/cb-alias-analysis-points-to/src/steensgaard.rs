//! Steensgaard's analysis: every copy UNIFIES two points-to classes in a union-find, and recursively what they point
//! to. Almost linear, and coarser than Andersen.

use std::collections::{BTreeMap, BTreeSet, HashSet};

use crate::constraints::{Con, Cons};
use crate::ir::pairs_of;

struct Steens {
    parent: Vec<u32>,
    pts: Vec<Option<u32>>,
    fields: Vec<BTreeMap<usize, u32>>,
}

impl Steens {
    fn fresh(&mut self) -> u32 {
        let id = self.parent.len() as u32;
        self.parent.push(id);
        self.pts.push(None);
        self.fields.push(BTreeMap::new());
        id
    }
    fn find(&mut self, mut n: u32) -> u32 {
        let mut r = n;
        while self.parent[r as usize] != r {
            r = self.parent[r as usize];
        }
        while self.parent[n as usize] != r {
            let nx = self.parent[n as usize];
            self.parent[n as usize] = r;
            n = nx;
        }
        r
    }
    /// Union two classes and, recursively, what they point to / their fields (that recursion is the whole algorithm).
    fn join(&mut self, a: u32, b: u32) {
        let (a, b) = (self.find(a), self.find(b));
        if a == b {
            return;
        }
        self.parent[b as usize] = a;
        let pb = self.pts[b as usize].take();
        let fb = std::mem::take(&mut self.fields[b as usize]);
        match (self.pts[a as usize], pb) {
            (Some(x), Some(y)) => self.join(x, y),
            (None, Some(y)) => self.pts[a as usize] = Some(y),
            _ => {}
        }
        for (f, c) in fb {
            let ra = self.find(a);
            let cur = self.fields[ra as usize].get(&f).copied();
            match cur {
                Some(x) => self.join(x, c),
                None => {
                    let r = self.find(a);
                    self.fields[r as usize].insert(f, c);
                }
            }
        }
    }
    fn ensure_pts(&mut self, c: u32) -> u32 {
        let c = self.find(c);
        if let Some(p) = self.pts[c as usize] {
            return p;
        }
        let p = self.fresh();
        let c = self.find(c);
        self.pts[c as usize] = Some(p);
        p
    }
    fn ensure_field(&mut self, c: u32, f: usize) -> u32 {
        let c = self.find(c);
        if let Some(&x) = self.fields[c as usize].get(&f) {
            return x;
        }
        let x = self.fresh();
        let c = self.find(c);
        self.fields[c as usize].insert(f, x);
        x
    }
}

/// Returns (may-alias pairs, number of equivalence classes among variables+objects).
pub(crate) fn run_steens(c: &Cons, nmain: usize) -> (BTreeSet<(usize, usize)>, usize) {
    let mut s = Steens {
        parent: vec![],
        pts: vec![],
        fields: vec![],
    };
    for _ in 0..c.nvars + c.objs.len() as u32 {
        s.fresh();
    }
    let obj_class = |o: u32| c.nvars + o;
    for con in &c.cons {
        match *con {
            Con::Addr(x, o) => {
                let p = s.ensure_pts(x);
                s.join(p, obj_class(o));
            }
            Con::Copy(x, y) => {
                let (p, q) = (s.ensure_pts(x), s.ensure_pts(y));
                s.join(p, q);
            }
            Con::Load(x, y, f) => {
                let yp = s.ensure_pts(y);
                let fc = s.ensure_field(yp, f);
                let (a, b) = (s.ensure_pts(x), s.ensure_pts(fc));
                s.join(a, b);
            }
            Con::Store(x, f, y) => {
                let xp = s.ensure_pts(x);
                let fc = s.ensure_field(xp, f);
                let (a, b) = (s.ensure_pts(fc), s.ensure_pts(y));
                s.join(a, b);
            }
        }
    }
    let mut cls: Vec<Option<u32>> = vec![];
    for v in 0..nmain {
        let n = c.vars[&(0, 0, v)];
        let rn = s.find(n);
        let p = s.pts[rn as usize].map(|p| s.find(p));
        cls.push(p);
    }
    let pairs = pairs_of(nmain, |x, y| cls[x].is_some() && cls[x] == cls[y]);
    let reps: HashSet<u32> = (0..c.nvars + c.objs.len() as u32)
        .map(|n| s.find(n))
        .collect();
    (pairs, reps.len())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::constraints::gen_cons;
    use crate::ir::{B, Prog, parse};

    fn steens(src: &str, nvars: usize) -> BTreeSet<(usize, usize)> {
        let mut b = B::default();
        let body = parse(src, &mut b);
        let p = Prog {
            nvars,
            funcs: vec![],
            body,
        };
        run_steens(&gen_cons(&p, 0, true), nvars).0
    }

    #[test]
    fn one_shared_copy_unifies_both_targets() {
        // r = p; r = q makes p and q point into one class
        assert!(steens("x0 = new\nx1 = new\nx2 = x0\nx2 = x1", 3).contains(&(0, 1)));
    }

    #[test]
    fn variables_that_never_meet_stay_apart() {
        assert!(steens("x0 = new\nx1 = new\nx2 = x0", 3) == [(0, 2)].into());
    }

    #[test]
    fn a_variable_that_points_nowhere_aliases_nothing() {
        assert!(steens("x0 = null\nx1 = null", 2).is_empty());
    }
}
