//! Tree extraction: the cheapest term in a class. With a monotone cost, a bottom-up fixpoint over classes is the
//! exact dynamic program. `optimise` runs the whole pipeline: add, saturate, extract.

use std::collections::{HashMap, HashSet};

use crate::egraph::{EGraph, ENode, Id};
use crate::lang::{Op, Term};
use crate::rules::Rewrite;
use crate::saturate::{Limits, Report, run};

pub fn cost_size(_: Op) -> u64 {
    1
}

/// "Hardware" weights: multiplication is expensive (think matrix multiply in a tensor setting), shifts are cheap.
pub fn cost_weighted(op: Op) -> u64 {
    match op {
        Op::Num(_) | Op::Var(_) => 1,
        Op::Add | Op::Sub | Op::Shl => 2,
        Op::Mul => 10,
    }
}

/// Bottom-up fixpoint: cost[c] = min over nodes (op cost + sum of child costs). Costs are positive so a cycle through a
/// class can never be cheaper than leaving it, hence the best choice graph is acyclic and the term is finite.
pub(crate) fn best_choices(eg: &EGraph, cost: &dyn Fn(Op) -> u64) -> HashMap<Id, (u64, ENode)> {
    let mut best: HashMap<Id, (u64, ENode)> = HashMap::new();
    loop {
        let mut changed = false;
        for (&id, c) in &eg.classes {
            for n in &c.nodes {
                let mut total = cost(n.op);
                let mut ok = true;
                for &k in &n.kids {
                    match best.get(&eg.find(k)) {
                        Some((kc, _)) => total += kc,
                        None => {
                            ok = false;
                            break;
                        }
                    }
                }
                if ok && best.get(&id).is_none_or(|(old, _)| total < *old) {
                    best.insert(id, (total, n.clone()));
                    changed = true;
                }
            }
        }
        if !changed {
            return best;
        }
    }
}

fn build_term(eg: &EGraph, best: &HashMap<Id, (u64, ENode)>, id: Id) -> Term {
    let (_, n) = &best[&eg.find(id)];
    Term {
        op: n.op,
        kids: n.kids.iter().map(|&k| build_term(eg, best, k)).collect(),
    }
}

pub fn extract(eg: &EGraph, root: Id, cost: &dyn Fn(Op) -> u64) -> (u64, Term) {
    let best = best_choices(eg, cost);
    (best[&eg.find(root)].0, build_term(eg, &best, root))
}

/// Number of distinct classes the chosen term touches (its size as a DAG with sharing).
pub(crate) fn dag_size(eg: &EGraph, best: &HashMap<Id, (u64, ENode)>, root: Id) -> usize {
    let mut seen = HashSet::new();
    let mut stack = vec![eg.find(root)];
    while let Some(c) = stack.pop() {
        if seen.insert(c) {
            stack.extend(best[&c].1.kids.iter().map(|&k| eg.find(k)));
        }
    }
    seen.len()
}

/// Independent oracle: table[d][class] = cheapest term of depth <= d, built layer by layer (no fixpoint iteration).
pub(crate) fn min_cost_by_depth(eg: &EGraph, root: Id, cost: &dyn Fn(Op) -> u64) -> u64 {
    let depth = eg.classes.len() + 1;
    let mut table: HashMap<Id, u64> = HashMap::new();
    for _ in 0..depth {
        let mut next = table.clone();
        for (&id, c) in &eg.classes {
            for n in &c.nodes {
                let mut total = cost(n.op);
                let mut ok = true;
                for &k in &n.kids {
                    match table.get(&eg.find(k)) {
                        Some(v) => total += v,
                        None => ok = false,
                    }
                }
                if ok && next.get(&id).is_none_or(|&o| total < o) {
                    next.insert(id, total);
                }
            }
        }
        table = next;
    }
    table[&eg.find(root)]
}

pub fn term_cost(t: &Term, cost: &dyn Fn(Op) -> u64) -> u64 {
    cost(t.op) + t.kids.iter().map(|k| term_cost(k, cost)).sum::<u64>()
}

pub fn optimise(
    t: &Term,
    rules: &[Rewrite],
    lim: &Limits,
    cost: &dyn Fn(Op) -> u64,
) -> (Term, Report, EGraph, Id) {
    let mut eg = EGraph::default();
    let root = eg.add_term(t);
    eg.rebuild();
    let rep = run(&mut eg, rules, lim);
    let (_, out) = extract(&eg, root, cost);
    (out, rep, eg, root)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lang::parse_term;
    use crate::rules::full_rules;

    #[test]
    fn the_cost_function_decides_what_is_best() {
        let lim = Limits {
            iters: 6,
            nodes: 2000,
            match_limit: 100,
            backoff: true,
        };
        let t = parse_term("(* x 2)");
        let (by_size, ..) = optimise(&t, &full_rules(), &lim, &cost_size);
        let (by_weight, ..) = optimise(&t, &full_rules(), &lim, &cost_weighted);
        assert_eq!(
            term_cost(&by_size, &cost_size),
            3,
            "every form of x*2 has three nodes"
        );
        assert_eq!(
            by_weight.to_string(),
            "(+ x x)",
            "a multiplication costs 10, an add 2"
        );
    }

    #[test]
    fn extraction_reads_the_input_back_when_nothing_ran() {
        let mut eg = EGraph::default();
        let t = parse_term("(- (* a b) c)");
        let root = eg.add_term(&t);
        eg.rebuild();
        let (cost, out) = extract(&eg, root, &cost_weighted);
        assert_eq!(out, t);
        assert_eq!(cost, term_cost(&t, &cost_weighted));
    }
}
