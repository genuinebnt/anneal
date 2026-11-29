//! Register allocation, two ways, both with spill-and-retry.
//!
//! Chaitin-Briggs graph colouring simplifies nodes of degree < K, optimistically pushes the cheapest spill candidate
//! when stuck (Briggs), and colours in reverse, biased towards move partners so copies vanish. Poletto-Sarkar linear
//! scan keeps one [start, end] interval per variable and spills the active interval that ends furthest away. A spill
//! is rewritten with load-before-use and store-after-def temporaries that are themselves unspillable, then we retry.
//! Spill cost weights uses by 10^loop-depth.

use std::collections::{BTreeSet, HashMap, HashSet};

use crate::dom::{compute_dom, loop_depths, rpo_order};
use crate::ir::{Func, Inst, Opnd, Rhs, Var};
use crate::liveness::{Graph, Liveness, build_graph, liveness};

/// Weight of each variable's defs and uses by 10^loop depth: spilling something used in a hot loop is expensive.
fn spill_costs(f: &Func) -> Vec<f64> {
    let depth = loop_depths(f, &compute_dom(f));
    let mut cost = vec![0.0; f.names.len()];
    for (b, blk) in f.blocks.iter().enumerate() {
        let w = 10f64.powi(depth[b] as i32);
        for inst in &blk.insts {
            inst.def()
                .into_iter()
                .chain(inst.uses())
                .for_each(|x| cost[x] += w);
        }
        blk.term.uses().into_iter().for_each(|x| cost[x] += w);
    }
    cost
}

type Alloc = Result<Vec<usize>, Vec<Var>>; // register per variable, or the variables that must be spilled

fn colour_graph(g: &Graph, k: usize, cost: &[f64], pinned: &HashSet<Var>) -> Alloc {
    let nodes: Vec<usize> = (0..g.adj.len()).filter(|&x| g.present[x]).collect();
    let mut degree: Vec<usize> = g.adj.iter().map(|a| a.len()).collect();
    let mut removed = vec![false; g.adj.len()];
    let mut stack = vec![];
    // Simplify: remove low-degree nodes (they are always colourable); when stuck push the cheapest spill candidate
    // optimistically (Briggs): it may still find a free colour at select time because neighbours can share colours.
    while stack.len() < nodes.len() {
        let easy = nodes
            .iter()
            .copied()
            .find(|&x| !removed[x] && degree[x] < k);
        let pick = easy.unwrap_or_else(|| {
            let metric = |x: &usize| {
                if pinned.contains(x) {
                    f64::INFINITY
                } else {
                    cost[*x] / degree[*x].max(1) as f64
                }
            };
            nodes
                .iter()
                .copied()
                .filter(|&x| !removed[x])
                .min_by(|a, b| metric(a).partial_cmp(&metric(b)).unwrap())
                .unwrap()
        });
        removed[pick] = true;
        stack.push(pick);
        for &nb in &g.adj[pick] {
            degree[nb] = degree[nb].saturating_sub(1);
        }
    }
    let mut colour = vec![usize::MAX; g.adj.len()];
    let mut spills = vec![];
    while let Some(x) = stack.pop() {
        let used: HashSet<usize> = g.adj[x]
            .iter()
            .map(|&n| colour[n])
            .filter(|&c| c != usize::MAX)
            .collect();
        // Bias: prefer the colour of a move partner so the copy becomes `mov r, r` and is deleted.
        let partner = g.moves.iter().filter_map(|&(d, s)| {
            if d == x {
                Some(s)
            } else if s == x {
                Some(d)
            } else {
                None
            }
        });
        let biased = partner
            .map(|p| colour[p])
            .find(|&c| c != usize::MAX && !used.contains(&c));
        match biased.or_else(|| (0..k).find(|c| !used.contains(c))) {
            Some(c) => colour[x] = c,
            None => spills.push(x),
        }
    }
    if spills.is_empty() {
        Ok(colour)
    } else {
        Err(spills)
    }
}

/// One interval per variable, positions: use of instruction i at 2i, its definition at 2i+1 (so `d = a + b` lets d reuse
/// a's register), block boundaries extended for variables live across them.
fn linear_scan(f: &Func, lv: &Liveness, k: usize, pinned: &HashSet<Var>) -> Alloc {
    let nv = f.names.len();
    let (mut start, mut end) = (vec![usize::MAX; nv], vec![0usize; nv]);
    let mut touch = |x: Var, p: usize| {
        start[x] = start[x].min(p);
        end[x] = end[x].max(p);
    };
    let mut idx = 0;
    for &b in &rpo_order(f) {
        let blk = &f.blocks[b];
        let first = 2 * idx;
        for inst in &blk.insts {
            inst.uses().into_iter().for_each(|u| touch(u, 2 * idx));
            if let Some(d) = inst.def() {
                touch(d, 2 * idx + 1);
            }
            idx += 1;
        }
        blk.term.uses().into_iter().for_each(|u| touch(u, 2 * idx));
        let last = 2 * idx + 1;
        idx += 1;
        lv.live_in[b].iter().for_each(|x| touch(x, first));
        lv.live_out[b].iter().for_each(|x| touch(x, last));
    }
    let mut order: Vec<Var> = (0..nv).filter(|&x| start[x] != usize::MAX).collect();
    order.sort_by_key(|&x| (start[x], x));
    let mut reg = vec![usize::MAX; nv];
    let mut free: BTreeSet<usize> = (0..k).collect();
    let mut active: Vec<Var> = vec![];
    let mut spills = vec![];
    for x in order {
        active.retain(|&a| {
            let keep = end[a] >= start[x];
            if !keep {
                free.insert(reg[a]);
            }
            keep
        });
        if let Some(&r) = free.iter().next() {
            free.remove(&r);
            reg[x] = r;
            active.push(x);
            continue;
        }
        // All registers busy: spill whichever of (active + current) ends last; that frees the most future room.
        let victim = active
            .iter()
            .copied()
            .chain([x])
            .filter(|a| !pinned.contains(a))
            .max_by_key(|&a| (end[a], a))
            .expect("only unspillable values are live");
        if victim == x {
            spills.push(x);
        } else {
            reg[x] = std::mem::replace(&mut reg[victim], usize::MAX);
            active.retain(|&a| a != victim);
            active.push(x);
            spills.push(victim);
        }
    }
    if spills.is_empty() {
        Ok(reg)
    } else {
        Err(spills)
    }
}

/// Rewrites each spilled variable: a load into a fresh short-lived temp before every use, a store after every definition.
/// The temps are "pinned" (never spilled again) which guarantees the retry loop terminates.
fn spill_rewrite(f: &mut Func, spills: &[Var], pinned: &mut HashSet<Var>) {
    let slot_of: HashMap<Var, usize> = spills
        .iter()
        .enumerate()
        .map(|(i, &x)| (x, f.nslots + i))
        .collect();
    f.nslots += spills.len();
    let mut tmp = |f: &mut Func, x: Var| {
        let n = f.names.len();
        let t = f.new_var(format!("{}.sp{n}", f.names[x]), Some(f.orig[x]));
        pinned.insert(t);
        t
    };
    let mut entry_stores = vec![];
    for i in 0..f.params.len() {
        if let Some(&s) = slot_of.get(&f.params[i]) {
            let t = tmp(f, f.params[i]);
            f.params[i] = t;
            entry_stores.push(Inst::Store(s, Opnd::Var(t)));
        }
    }
    for b in 0..f.blocks.len() {
        let old = std::mem::take(&mut f.blocks[b].insts);
        let mut out: Vec<Inst> = if b == 0 {
            std::mem::take(&mut entry_stores)
        } else {
            vec![]
        };
        for mut inst in old {
            let mut loaded: HashMap<Var, Var> = HashMap::new();
            for op in inst.operands_mut() {
                if let Opnd::Var(x) = *op
                    && let Some(&s) = slot_of.get(&x)
                {
                    let t = *loaded.entry(x).or_insert_with(|| {
                        let t = tmp(f, x);
                        out.push(Inst::Def(t, Rhs::Load(s)));
                        t
                    });
                    *op = Opnd::Var(t);
                }
            }
            let spilled_def = inst.def().and_then(|d| slot_of.get(&d).map(|&s| (d, s)));
            if let (Some((d, s)), Inst::Def(dst, _)) = (spilled_def, &mut inst) {
                let t = tmp(f, d);
                *dst = t;
                out.push(inst);
                out.push(Inst::Store(s, Opnd::Var(t)));
            } else {
                out.push(inst);
            }
        }
        let mut term = f.blocks[b].term;
        for op in term.operands_mut() {
            if let Opnd::Var(x) = *op
                && let Some(&s) = slot_of.get(&x)
            {
                let t = tmp(f, x);
                out.push(Inst::Def(t, Rhs::Load(s)));
                *op = Opnd::Var(t);
            }
        }
        f.blocks[b].term = term;
        f.blocks[b].insts = out;
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Strategy {
    GraphColouring,
    LinearScan,
}

pub(crate) struct Allocated {
    pub(crate) func: Func,
    pub(crate) reg: Vec<usize>,
    pub(crate) spilled: usize, // original variables that went to stack slots
}

pub(crate) fn allocate(f: &Func, k: usize, strat: Strategy) -> Allocated {
    let mut f = f.clone();
    let (mut pinned, mut spilled) = (HashSet::new(), 0);
    for _round in 1..=30 {
        let lv = liveness(&f);
        let res = match strat {
            Strategy::GraphColouring => {
                colour_graph(&build_graph(&f, &lv), k, &spill_costs(&f), &pinned)
            }
            Strategy::LinearScan => linear_scan(&f, &lv, k, &pinned),
        };
        match res {
            Ok(reg) => {
                return Allocated {
                    func: f,
                    reg,
                    spilled,
                };
            }
            Err(sp) => {
                assert!(
                    sp.iter().all(|x| !pinned.contains(x)),
                    "tried to spill a spill temp: K too small"
                );
                spilled += sp.len();
                spill_rewrite(&mut f, &sp, &mut pinned);
            }
        }
    }
    panic!("allocation did not converge");
}

/// The invariant the whole allocator exists for: interfering variables never share a register.
pub(crate) fn check_allocation(a: &Allocated, k: usize) -> usize {
    let lv = liveness(&a.func);
    let g = build_graph(&a.func, &lv);
    for x in (0..g.adj.len()).filter(|&x| g.present[x]) {
        assert!(a.reg[x] < k, "{} has no register", a.func.names[x]);
        for &y in &g.adj[x] {
            assert_ne!(
                a.reg[x], a.reg[y],
                "{} and {} interfere but share r{}",
                a.func.names[x], a.func.names[y], a.reg[x]
            );
        }
    }
    g.edges()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dom::compute_dom;
    use crate::interp::interp;
    use crate::opt::optimise;
    use crate::out_of_ssa::{CORRECT, lower_phis};
    use crate::source::tests::sum_to;
    use crate::source::{eval_prog, lower_prog};
    use crate::ssa::to_ssa;

    fn lowered() -> Func {
        let mut f = lower_prog(&sum_to());
        let d = compute_dom(&f);
        to_ssa(&mut f, &d);
        optimise(&mut f);
        lower_phis(&mut f, CORRECT);
        f
    }

    #[test]
    fn both_allocators_give_a_valid_assignment() {
        let f = lowered();
        for k in [2, 3, 6] {
            for strat in [Strategy::GraphColouring, Strategy::LinearScan] {
                let a = allocate(&f, k, strat);
                check_allocation(&a, k); // no two interfering variables share a register
                for n in -1..6 {
                    assert_eq!(interp(&a.func, &[n]), eval_prog(&sum_to(), &[n]));
                }
            }
        }
    }

    #[test]
    fn enough_registers_means_no_spills() {
        let a = allocate(&lowered(), 6, Strategy::GraphColouring);
        assert_eq!(a.spilled, 0);
    }
}
