//! DAG extraction: shared sub-terms are paid for once. Optimal DAG extraction is NP-hard, so there is a greedy
//! extractor and, for small e-graphs, an exhaustive branch and bound to compare it with.

use std::collections::{BTreeMap, HashMap};

use crate::egraph::{EGraph, ENode, Id};
use crate::lang::{Op, Term};

/// One chosen node per class: an extraction as a DAG rather than a tree.
pub(crate) type Choice = BTreeMap<Id, ENode>;

/// Cost of the DAG reachable from `root` (each class paid once). `None` if the choices contain a cycle.
pub(crate) fn dag_cost(
    eg: &EGraph,
    choice: &Choice,
    root: Id,
    cost: &dyn Fn(Op) -> u64,
) -> Option<u64> {
    fn go(
        eg: &EGraph,
        ch: &Choice,
        c: Id,
        cost: &dyn Fn(Op) -> u64,
        done: &mut HashMap<Id, bool>,
    ) -> Option<u64> {
        match done.get(&c) {
            Some(true) => return Some(0), // already paid for
            Some(false) => return None,   // still on the DFS stack: a cycle
            None => {}
        }
        done.insert(c, false);
        let n = &ch[&c];
        let mut total = cost(n.op);
        for &k in &n.kids {
            total += go(eg, ch, eg.find(k), cost, done)?;
        }
        done.insert(c, true);
        Some(total)
    }
    go(eg, choice, eg.find(root), cost, &mut HashMap::new())
}

pub(crate) fn term_of_choice(eg: &EGraph, choice: &Choice, id: Id) -> Term {
    let n = &choice[&eg.find(id)];
    Term {
        op: n.op,
        kids: n
            .kids
            .iter()
            .map(|&k| term_of_choice(eg, choice, k))
            .collect(),
    }
}

/// Greedy bottom-up DAG extraction. Terminates because a class is only updated when its cost strictly decreases.
pub(crate) fn extract_dag_greedy(eg: &EGraph, root: Id, cost: &dyn Fn(Op) -> u64) -> (u64, Choice) {
    let mut best: HashMap<Id, (u64, Choice)> = HashMap::new();
    let mut changed = true;
    while changed {
        changed = false;
        for (&id, c) in &eg.classes {
            for n in &c.nodes {
                if !n.kids.iter().all(|&k| best.contains_key(&eg.find(k))) {
                    continue;
                }
                let mut choice = Choice::new();
                for &k in &n.kids {
                    for (&cl, picked) in &best[&eg.find(k)].1 {
                        choice.entry(cl).or_insert_with(|| picked.clone());
                    }
                }
                if choice.contains_key(&id) {
                    continue; // a child already uses this class: choosing `n` here would close a cycle
                }
                choice.insert(id, n.clone());
                // mixing two children's choices can create a cycle or orphan an entry: `dag_cost` handles both
                let Some(total) = dag_cost(eg, &choice, id, cost) else {
                    continue;
                };
                if best.get(&id).is_none_or(|(old, _)| total < *old) {
                    best.insert(id, (total, choice));
                    changed = true;
                }
            }
        }
    }
    let (c, choice) = best.remove(&eg.find(root)).expect("root has a finite term");
    (c, choice)
}

/// Exhaustive branch and bound: choose one node for every class that becomes needed. Exponential; small e-graphs only.
pub(crate) fn dag_optimal(eg: &EGraph, root: Id, cost: &dyn Fn(Op) -> u64) -> u64 {
    fn go(
        eg: &EGraph,
        root: Id,
        cost: &dyn Fn(Op) -> u64,
        pending: &mut Vec<Id>,
        ch: &mut Choice,
        acc: u64,
        best: &mut u64,
    ) {
        if acc >= *best {
            return; // costs are positive, so this branch can only get worse
        }
        let Some(c) = pending.pop() else {
            if dag_cost(eg, ch, root, cost).is_some() {
                *best = acc;
            }
            return;
        };
        if ch.contains_key(&c) {
            go(eg, root, cost, pending, ch, acc, best);
        } else {
            for n in &eg.classes[&c].nodes {
                let len = pending.len();
                pending.extend(n.kids.iter().map(|&k| eg.find(k)));
                ch.insert(c, n.clone());
                go(eg, root, cost, pending, ch, acc + cost(n.op), best);
                ch.remove(&c);
                pending.truncate(len);
            }
        }
        pending.push(c);
    }
    let mut best = u64::MAX;
    go(
        eg,
        root,
        cost,
        &mut vec![eg.find(root)],
        &mut Choice::new(),
        0,
        &mut best,
    );
    best
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::extract::{cost_size, extract};
    use crate::lang::parse_term;

    #[test]
    fn a_shared_class_is_paid_for_once() {
        let mut eg = EGraph::default();
        let root = eg.add_term(&parse_term("(+ (* a b) (* a b))"));
        eg.rebuild();
        let (tree, _) = extract(&eg, root, &cost_size);
        let (dag, choice) = extract_dag_greedy(&eg, root, &cost_size);
        assert_eq!(tree, 7, "as a tree: + and two copies of (* a b)");
        assert_eq!(dag, 4, "as a DAG: +, *, a, b");
        assert_eq!(dag, dag_optimal(&eg, root, &cost_size));
        assert_eq!(dag_cost(&eg, &choice, root, &cost_size), Some(dag));
    }
}
