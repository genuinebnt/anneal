//! An order-statistic treap in an arena (a `Vec` of nodes with parent pointers). Each node counts its subtree, in
//! total and visible, so index to node and node to index are both O(log n), and so is insertion at a position.

use crate::engine::Id;

const NIL: u32 = u32::MAX;
#[derive(Clone, Debug)]
pub(crate) struct TN {
    l: u32,
    r: u32,
    p: u32,
    pri: u32,
    tot: u32,
    vis: u32,
    pub(crate) del: bool,
    pub(crate) id: Id,
    pub(crate) ch: char,
}
pub(crate) struct Treap {
    pub(crate) n: Vec<TN>,
    root: u32,
    seed: u64,
}
impl Default for Treap {
    fn default() -> Self {
        Treap::new()
    }
}
impl Treap {
    pub(crate) fn new() -> Treap {
        Treap {
            n: vec![],
            root: NIL,
            seed: 0x1234_5678_9ABC_DEF1,
        }
    }
    fn rng(&mut self) -> u32 {
        self.seed ^= self.seed << 13;
        self.seed ^= self.seed >> 7;
        self.seed ^= self.seed << 17;
        (self.seed >> 16) as u32
    }
    fn tot(&self, i: u32) -> u32 {
        if i == NIL { 0 } else { self.n[i as usize].tot }
    }
    fn vis(&self, i: u32) -> u32 {
        if i == NIL { 0 } else { self.n[i as usize].vis }
    }
    fn pull(&mut self, i: u32) {
        let (l, r) = (self.n[i as usize].l, self.n[i as usize].r);
        let (t, v) = (
            1 + self.tot(l) + self.tot(r),
            (!self.n[i as usize].del) as u32 + self.vis(l) + self.vis(r),
        );
        let x = &mut self.n[i as usize];
        x.tot = t;
        x.vis = v;
    }
    pub(crate) fn len_total(&self) -> usize {
        self.tot(self.root) as usize
    }
    pub(crate) fn len_visible(&self) -> usize {
        self.vis(self.root) as usize
    }
    /// Insert a new node so that it ends up at total index `pos` (0 = first). Returns its arena handle.
    pub(crate) fn insert_at(&mut self, pos: usize, id: Id, ch: char) -> u32 {
        assert!(pos <= self.len_total());
        let new = self.n.len() as u32;
        let pri = self.rng();
        self.n.push(TN {
            l: NIL,
            r: NIL,
            p: NIL,
            pri,
            tot: 1,
            vis: 1,
            del: false,
            id,
            ch,
        });
        if self.root == NIL {
            self.root = new;
            return new;
        }
        let (mut x, mut pos) = (self.root, pos as u32);
        loop {
            let tl = self.tot(self.n[x as usize].l);
            self.n[x as usize].tot += 1;
            self.n[x as usize].vis += 1;
            let go_left = pos <= tl;
            if !go_left {
                pos -= tl + 1;
            }
            let child = if go_left {
                self.n[x as usize].l
            } else {
                self.n[x as usize].r
            };
            if child == NIL {
                if go_left {
                    self.n[x as usize].l = new
                } else {
                    self.n[x as usize].r = new
                }
                self.n[new as usize].p = x;
                break;
            }
            x = child;
        }
        while self.n[new as usize].p != NIL
            && self.n[new as usize].pri > self.n[self.n[new as usize].p as usize].pri
        {
            self.rotate_up(new);
        }
        new
    }
    fn rotate_up(&mut self, x: u32) {
        let p = self.n[x as usize].p;
        let g = self.n[p as usize].p;
        if self.n[p as usize].l == x {
            let b = self.n[x as usize].r;
            self.n[p as usize].l = b;
            if b != NIL {
                self.n[b as usize].p = p
            }
            self.n[x as usize].r = p;
        } else {
            let b = self.n[x as usize].l;
            self.n[p as usize].r = b;
            if b != NIL {
                self.n[b as usize].p = p
            }
            self.n[x as usize].l = p;
        }
        self.n[p as usize].p = x;
        self.n[x as usize].p = g;
        if g == NIL {
            self.root = x;
        } else if self.n[g as usize].l == p {
            self.n[g as usize].l = x;
        } else {
            self.n[g as usize].r = x;
        }
        self.pull(p);
        self.pull(x);
    }
    pub(crate) fn by_total(&self, mut pos: usize) -> Option<u32> {
        let mut x = self.root;
        while x != NIL {
            let tl = self.tot(self.n[x as usize].l) as usize;
            if pos < tl {
                x = self.n[x as usize].l;
            } else if pos == tl {
                return Some(x);
            } else {
                pos -= tl + 1;
                x = self.n[x as usize].r;
            }
        }
        None
    }
    pub(crate) fn by_visible(&self, mut k: usize) -> Option<u32> {
        let mut x = self.root;
        while x != NIL {
            let nx = &self.n[x as usize];
            let vl = self.vis(nx.l) as usize;
            if k < vl {
                x = nx.l;
            } else if !nx.del && k == vl {
                return Some(x);
            } else {
                k -= vl + (!nx.del) as usize;
                x = nx.r;
            }
        }
        None
    }
    pub(crate) fn rank_total(&self, i: u32) -> usize {
        self.rank(i, |t, n| t.tot(n) as usize, |_| 1)
    }
    /// Number of visible nodes strictly before `i`.
    pub(crate) fn rank_visible(&self, i: u32) -> usize {
        self.rank(i, |t, n| t.vis(n) as usize, |x| (!x.del) as usize)
    }
    fn rank(
        &self,
        i: u32,
        cnt: impl Fn(&Treap, u32) -> usize,
        own: impl Fn(&TN) -> usize,
    ) -> usize {
        let mut pos = cnt(self, self.n[i as usize].l);
        let mut c = i;
        while self.n[c as usize].p != NIL {
            let p = self.n[c as usize].p;
            if self.n[p as usize].r == c {
                pos += cnt(self, self.n[p as usize].l) + own(&self.n[p as usize]);
            }
            c = p;
        }
        pos
    }
    pub(crate) fn set_deleted(&mut self, i: u32) {
        if self.n[i as usize].del {
            return;
        }
        self.n[i as usize].del = true;
        let mut c = i;
        while c != NIL {
            self.pull(c);
            c = self.n[c as usize].p;
        }
    }
    pub(crate) fn in_order(&self) -> Vec<u32> {
        let (mut out, mut st, mut x) = (vec![], vec![], self.root);
        while x != NIL || !st.is_empty() {
            while x != NIL {
                st.push(x);
                x = self.n[x as usize].l;
            }
            let y = st.pop().unwrap();
            out.push(y);
            x = self.n[y as usize].r;
        }
        out
    }
    pub(crate) fn height(&self) -> usize {
        fn h(t: &Treap, x: u32) -> usize {
            if x == NIL {
                0
            } else {
                1 + h(t, t.n[x as usize].l).max(h(t, t.n[x as usize].r))
            }
        }
        h(self, self.root)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(t: &Treap) -> Vec<u64> {
        t.in_order().iter().map(|h| t.n[*h as usize].id.1).collect()
    }

    #[test]
    fn inserting_at_a_position_puts_the_node_exactly_there() {
        let mut t = Treap::new();
        for (pos, k) in [(0, 1), (1, 2), (0, 3), (2, 4), (4, 5)] {
            t.insert_at(pos, (1, k), 'x');
        }
        assert_eq!(ids(&t), vec![3, 1, 4, 2, 5]);
        for (i, k) in ids(&t).into_iter().enumerate() {
            let h = t.by_total(i).unwrap();
            assert_eq!(t.n[h as usize].id.1, k);
            assert_eq!(t.rank_total(h), i);
        }
    }

    #[test]
    fn a_deleted_node_keeps_its_place_but_leaves_the_visible_index() {
        let mut t = Treap::new();
        let hs: Vec<u32> = (0..5)
            .map(|k| t.insert_at(k as usize, (1, k), 'x'))
            .collect();
        t.set_deleted(hs[1]);
        t.set_deleted(hs[1]); // twice is the same as once
        assert_eq!((t.len_total(), t.len_visible()), (5, 4));
        assert_eq!(t.by_visible(1), Some(hs[2]));
        assert_eq!(t.rank_visible(hs[3]), 2);
        assert_eq!(t.rank_total(hs[3]), 3);
    }

    #[test]
    fn appending_in_order_keeps_the_tree_shallow() {
        let mut t = Treap::new();
        for k in 0..2000 {
            t.insert_at(k as usize, (1, k), 'x');
        }
        assert!(t.height() < 40, "height {}", t.height());
    }
}
