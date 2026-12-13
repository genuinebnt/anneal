//! Logoot/LSEQ: a dense position id per element, allocated between its neighbours with alternating boundary
//! strategies so both typing directions stay shallow.

use std::collections::BTreeMap;

use crate::codec::{R, W};
use crate::ids::{Id, Res, Rng};
use crate::seq::Seq;

type Pos = Vec<(u32, u32, u32)>; // (digit, site, counter) per level
#[derive(Clone, Debug, PartialEq, Default)]
pub(crate) struct Logoot {
    by_pos: BTreeMap<Pos, (Id, Option<Id>)>,
    pos_of: BTreeMap<Id, Pos>,
}
/// Allocate a position strictly between `p` and `q` (None = document edge). Levels get exponentially bigger digit
/// spaces and alternate "allocate near the left" / "near the right" (the LSEQ idea) so both typing directions stay shallow.
fn alloc(p: Option<&Pos>, q: Option<&Pos>, site: u32, ctr: u32, rng: &mut Rng) -> Pos {
    let mut out = Pos::new();
    let (mut pt, mut qt) = (p.is_some(), q.is_some());
    for level in 0.. {
        let base = 16u32 << level.min(20);
        let pc = if pt {
            p.unwrap().get(level).copied()
        } else {
            None
        };
        if pc.is_none() {
            pt = false;
        }
        let qc = if qt { Some(q.unwrap()[level]) } else { None };
        let (lo, hi) = (pc.map_or(0, |c| c.0), qc.map_or(base, |c| c.0));
        if hi > lo + 1 {
            let step = 1 + rng.below(((hi - lo - 1) as usize).min(10)) as u32;
            out.push((
                if level % 2 == 0 { lo + step } else { hi - step },
                site,
                ctr,
            ));
            return out;
        }
        let c = pc.unwrap_or((0, 0, 0)); // minimal padding component: never exceeds q's component
        out.push(c);
        qt = qt && qc == Some(c);
    }
    unreachable!()
}
impl Seq for Logoot {
    type Node = (Id, Pos);
    const NAME: &'static str = "Logoot";
    fn local_insert(&mut self, id: Id, idx: usize, rng: &mut Rng) -> Self::Node {
        let vis: Vec<&Pos> = self
            .by_pos
            .iter()
            .filter(|(_, v)| v.1.is_none())
            .map(|(p, _)| p)
            .collect();
        assert!(idx <= vis.len());
        let p = if idx == 0 { None } else { Some(vis[idx - 1]) };
        let q = vis.get(idx).copied();
        let pos = alloc(p, q, id.0, id.1 as u32, rng);
        let n = (id, pos);
        self.integrate(&n);
        n
    }
    fn integrate(&mut self, (id, pos): &Self::Node) {
        if self.pos_of.contains_key(id) {
            return;
        }
        self.by_pos.insert(pos.clone(), (*id, None));
        self.pos_of.insert(*id, pos.clone());
    }
    fn tombstone(&mut self, id: Id, dot: Id) -> bool {
        let Some(pos) = self.pos_of.get(&id) else {
            return false;
        };
        let e = self.by_pos.get_mut(pos).unwrap();
        e.1 = Some(e.1.map_or(dot, |d| d.min(dot)));
        true
    }
    fn visible(&self) -> Vec<Id> {
        self.by_pos
            .values()
            .filter(|v| v.1.is_none())
            .map(|v| v.0)
            .collect()
    }
    fn contains(&self, id: Id) -> bool {
        self.pos_of.contains_key(&id)
    }
    fn merge(&mut self, o: &Self) {
        for (pos, (id, del)) in &o.by_pos {
            self.integrate(&(*id, pos.clone()));
            if let Some(d) = del {
                self.tombstone(*id, *d);
            }
        }
    }
    fn gc(&mut self, stable: &dyn Fn(Id) -> bool, _barrier: bool) -> usize {
        let dead: Vec<Pos> = self
            .by_pos
            .iter()
            .filter(|(_, v)| v.1.is_some_and(stable))
            .map(|(p, _)| p.clone())
            .collect();
        for p in &dead {
            let (id, _) = self.by_pos.remove(p).unwrap();
            self.pos_of.remove(&id);
        }
        dead.len()
    }
    fn total(&self) -> usize {
        self.by_pos.len()
    }
    fn encode(&self, w: &mut W) {
        w.u(self.by_pos.len() as u64);
        for (pos, (id, del)) in &self.by_pos {
            w.id(*id);
            w.opt(*del);
            w.u(pos.len() as u64);
            for c in pos {
                w.u(c.0 as u64);
                w.u(c.1 as u64);
                w.u(c.2 as u64);
            }
        }
    }
    fn decode(r: &mut R) -> Res<Self> {
        let mut l = Self::default();
        for _ in 0..r.u()? {
            let (id, del) = (r.id()?, r.opt()?);
            let pos: Pos = (0..r.u()?)
                .map(|_| Ok((r.u()? as u32, r.u()? as u32, r.u()? as u32)))
                .collect::<Res<_>>()?;
            l.integrate(&(id, pos));
            if let Some(d) = del {
                l.tombstone(id, d);
            }
        }
        Ok(l)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn alloc_lands_strictly_between_its_neighbours() {
        let mut rng = Rng::new(3);
        let mut p = alloc(None, None, 1, 1, &mut rng);
        let q = alloc(Some(&p), None, 1, 2, &mut rng);
        assert!(p < q);
        for k in 0..200 {
            let m = alloc(Some(&p), Some(&q), 2, k, &mut rng);
            assert!(p < m && m < q, "{p:?} < {m:?} < {q:?}");
            p = m; // squeeze towards q: the path grows a level at a time
        }
    }

    #[test]
    fn the_order_is_the_order_of_positions_and_tombstones_hide() {
        let mut rng = Rng::new(4);
        let mut l = Logoot::default();
        for (k, at) in [0, 1, 1, 0].into_iter().enumerate() {
            l.local_insert((1, k as u64 + 1), at, &mut rng);
        }
        assert_eq!(l.visible(), vec![(1, 4), (1, 1), (1, 3), (1, 2)]);
        l.tombstone((1, 3), (2, 1));
        assert_eq!(l.visible(), vec![(1, 4), (1, 1), (1, 2)]);
        let mut w = W(vec![]);
        l.encode(&mut w);
        assert_eq!(Logoot::decode(&mut R { b: &w.0, p: 0 }).unwrap(), l);
    }
}
