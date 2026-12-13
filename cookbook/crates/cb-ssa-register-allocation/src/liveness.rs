//! Liveness by backward dataflow to a fixpoint, over bit sets, and the interference graph it gives: two variables
//! interfere when one is defined while the other is live. A copy's source and destination do not interfere, so they
//! can share a register and the copy disappears.

use std::collections::{BTreeSet, HashSet};

use crate::dom::rpo_order;
use crate::ir::{Func, Inst, Opnd, Rhs, Var};

#[derive(Clone, PartialEq)]
pub(crate) struct BitSet(Vec<u64>);
impl BitSet {
    fn new(n: usize) -> Self {
        BitSet(vec![0; n.div_ceil(64)])
    }
    fn insert(&mut self, i: usize) {
        self.0[i / 64] |= 1 << (i % 64);
    }
    fn remove(&mut self, i: usize) {
        self.0[i / 64] &= !(1 << (i % 64));
    }
    fn contains(&self, i: usize) -> bool {
        self.0[i / 64] >> (i % 64) & 1 == 1
    }
    fn union(&mut self, o: &BitSet) {
        self.0.iter_mut().zip(&o.0).for_each(|(a, b)| *a |= b);
    }
    pub(crate) fn iter(&self) -> impl Iterator<Item = usize> + '_ {
        (0..self.0.len() * 64).filter(|&i| self.contains(i))
    }
}

pub(crate) struct Liveness {
    pub(crate) live_in: Vec<BitSet>,
    pub(crate) live_out: Vec<BitSet>,
    pub(crate) rounds: usize,
}

/// Backward dataflow: out[b] = union of in[succ]; in[b] = use[b] | (out[b] - def[b]); iterate to a fixpoint.
pub(crate) fn liveness(f: &Func) -> Liveness {
    let (n, nv) = (f.blocks.len(), f.names.len());
    let (mut gen_, mut kill) = (vec![BitSet::new(nv); n], vec![BitSet::new(nv); n]);
    for (b, blk) in f.blocks.iter().enumerate() {
        assert!(blk.phis.is_empty(), "liveness runs after phi lowering");
        for inst in &blk.insts {
            for u in inst.uses() {
                if !kill[b].contains(u) {
                    gen_[b].insert(u);
                }
            }
            if let Some(d) = inst.def() {
                kill[b].insert(d);
            }
        }
        for u in blk.term.uses() {
            if !kill[b].contains(u) {
                gen_[b].insert(u);
            }
        }
    }
    let (mut live_in, mut live_out) = (vec![BitSet::new(nv); n], vec![BitSet::new(nv); n]);
    let mut order = rpo_order(f);
    order.reverse(); // postorder converges fastest for a backward problem
    let (mut changed, mut rounds) = (true, 0);
    while changed {
        changed = false;
        rounds += 1;
        for &b in &order {
            let mut out = BitSet::new(nv);
            for s in f.blocks[b].term.succs() {
                out.union(&live_in[s]);
            }
            let mut inn = gen_[b].clone();
            out.iter()
                .filter(|&x| !kill[b].contains(x))
                .for_each(|x| inn.insert(x));
            live_out[b] = out;
            if inn != live_in[b] {
                live_in[b] = inn;
                changed = true;
            }
        }
    }
    let params: HashSet<Var> = f.params.iter().copied().collect();
    assert!(
        live_in[0].iter().all(|x| params.contains(&x)),
        "a variable is used before any definition"
    );
    Liveness {
        live_in,
        live_out,
        rounds,
    }
}

pub(crate) struct Graph {
    pub(crate) adj: Vec<BTreeSet<usize>>,
    pub(crate) present: Vec<bool>,
    pub(crate) moves: Vec<(Var, Var)>,
}

impl Graph {
    fn edge(&mut self, a: usize, b: usize) {
        if a != b {
            self.adj[a].insert(b);
            self.adj[b].insert(a);
        }
    }
    pub(crate) fn edges(&self) -> usize {
        self.adj.iter().map(|s| s.len()).sum::<usize>() / 2
    }
}

/// At each definition d, d interferes with everything live just after it. For `d = s` the value is the same, so s and d may
/// share a register: skipping that edge is what lets the allocator coalesce copies for free.
pub(crate) fn build_graph(f: &Func, lv: &Liveness) -> Graph {
    let nv = f.names.len();
    let mut g = Graph {
        adj: vec![BTreeSet::new(); nv],
        present: vec![false; nv],
        moves: vec![],
    };
    for (b, blk) in f.blocks.iter().enumerate() {
        let mut live = lv.live_out[b].clone();
        for u in blk.term.uses() {
            live.insert(u);
            g.present[u] = true;
        }
        for inst in blk.insts.iter().rev() {
            if let Some(d) = inst.def() {
                g.present[d] = true;
                let src = if let Inst::Def(_, Rhs::Copy(Opnd::Var(s))) = inst {
                    Some(*s)
                } else {
                    None
                };
                if let Some(s) = src {
                    g.moves.push((d, s));
                }
                for l in live.iter() {
                    if Some(l) != src {
                        g.edge(d, l);
                    }
                }
                live.remove(d);
            }
            for u in inst.uses() {
                live.insert(u);
                g.present[u] = true;
            }
        }
    }
    let entry: Vec<usize> = lv.live_in[0].iter().collect(); // arguments arrive simultaneously
    for (i, &a) in entry.iter().enumerate() {
        g.present[a] = true;
        for &b in &entry[i + 1..] {
            g.edge(a, b);
        }
    }
    g
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::source::{Prog, Stmt, lower_prog, v};

    #[test]
    fn bit_sets_insert_remove_and_union() {
        let mut a = BitSet::new(130);
        a.insert(3);
        a.insert(129);
        let mut b = BitSet::new(130);
        b.insert(64);
        a.union(&b);
        a.remove(3);
        assert_eq!(a.iter().collect::<Vec<_>>(), [64, 129]);
    }

    #[test]
    fn a_copy_is_a_move_not_an_interference() {
        // b = a; return b + a would keep a live past the copy; return b alone does not
        let p = Prog {
            nparams: 1,
            nvars: 2,
            body: vec![Stmt::Assign(1, v(0))],
            ret: v(1),
        };
        let f = lower_prog(&p);
        let g = build_graph(&f, &liveness(&f));
        assert!(g.moves.contains(&(1, 0)), "the copy is recorded as a move");
        assert!(!g.adj[1].contains(&0), "so a and b may share a register");
    }
}
