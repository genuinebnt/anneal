//! The saturation loop: search every rule, apply every match, rebuild; repeat until nothing changes or a budget
//! runs out. A backoff scheduler bans a rule that matches too often, for a growing number of iterations.

use crate::egraph::{EGraph, Id};
use crate::ematch::Subst;
use crate::rules::Rewrite;

#[derive(Debug, PartialEq, Clone, Copy)]
pub enum Stop {
    Saturated,
    IterLimit,
    NodeLimit,
}

/// The budget of one saturation run. A plain settings struct: every field is public, so a caller writes it as a
/// literal (the same idea as egg's `Runner::with_iter_limit` and friends, without the builder).
pub struct Limits {
    pub iters: usize,
    pub nodes: usize,
    pub match_limit: usize, // per rule per iteration, doubled each time the rule is banned
    pub backoff: bool,
}

/// What a run did: how many iterations, why it stopped, and how the e-graph grew.
pub struct Report {
    pub iters: usize,
    pub stop: Stop,
    pub history: Vec<(usize, usize)>, // (e-nodes, e-classes) after each iteration
}

pub fn run(eg: &mut EGraph, rules: &[Rewrite], lim: &Limits) -> Report {
    let mut banned_until = vec![0usize; rules.len()];
    let mut times_banned = vec![0u32; rules.len()];
    let mut history = vec![];
    for iter in 0..lim.iters {
        let (n0, u0) = (eg.num_nodes(), eg.unions);
        let mut all: Vec<(usize, Vec<(Id, Subst)>)> = vec![];
        let mut any_banned = false;
        for (ri, r) in rules.iter().enumerate() {
            if lim.backoff && banned_until[ri] > iter {
                any_banned = true;
                continue;
            }
            let ms = eg.search(r);
            if lim.backoff && ms.len() > (lim.match_limit << times_banned[ri]) {
                banned_until[ri] = iter + (2usize << times_banned[ri]);
                times_banned[ri] += 1;
                any_banned = true;
                continue;
            }
            all.push((ri, ms));
        }
        'apply: for (ri, ms) in all {
            for (id, s) in ms {
                let new = eg.instantiate(&rules[ri].rhs, &s);
                eg.merge(id, new);
                if eg.num_nodes() > lim.nodes * 4 {
                    break 'apply; // hard stop inside one iteration so a bad rule cannot eat all memory
                }
            }
        }
        eg.rebuild();
        history.push((eg.num_nodes(), eg.classes.len()));
        if eg.num_nodes() > lim.nodes {
            return Report {
                iters: iter + 1,
                stop: Stop::NodeLimit,
                history,
            };
        }
        if eg.num_nodes() == n0 && eg.unions == u0 {
            if any_banned {
                banned_until.iter_mut().for_each(|b| *b = 0); // nothing changed only because rules sat out: release them
            } else {
                return Report {
                    iters: iter + 1,
                    stop: Stop::Saturated,
                    history,
                };
            }
        }
    }
    Report {
        iters: lim.iters,
        stop: Stop::IterLimit,
        history,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lang::parse_term;
    use crate::rules::{finite_rules, full_rules};

    fn limits(iters: usize, backoff: bool) -> Limits {
        Limits {
            iters,
            nodes: 10_000,
            match_limit: 40,
            backoff,
        }
    }

    #[test]
    fn a_finite_rule_set_saturates() {
        let mut eg = EGraph::default();
        eg.add_term(&parse_term("(+ (* a b) (* a c))"));
        eg.rebuild();
        let rep = run(&mut eg, &finite_rules(), &limits(20, false));
        assert_eq!(rep.stop, Stop::Saturated);
        assert_eq!(rep.history.len(), rep.iters);
    }

    #[test]
    fn associativity_does_not_saturate() {
        let mut eg = EGraph::default();
        eg.add_term(&parse_term("(+ x (+ y (+ z (+ a b))))"));
        eg.rebuild();
        let rep = run(&mut eg, &full_rules(), &limits(4, false));
        assert_eq!(rep.stop, Stop::IterLimit);
        assert!(
            rep.history.windows(2).all(|w| w[0].0 <= w[1].0),
            "e-graphs only grow"
        );
    }
}
