//! E-matching: find every (class, substitution) where a pattern matches some e-node in the class. It is a
//! backtracking search through classes, not terms. `instantiate` adds a rule's right-hand side.

use crate::egraph::{EGraph, ENode, Id};
use crate::rules::{Pat, Rewrite};

pub(crate) type Subst = Vec<Option<Id>>;

impl EGraph {
    fn ematch(&self, p: &Pat, class: Id, s: &Subst) -> Vec<Subst> {
        match p {
            Pat::Var(v) => match s[*v] {
                Some(bound) if self.find(bound) == class => vec![s.clone()],
                Some(_) => vec![],
                None => {
                    let mut s2 = s.clone();
                    s2[*v] = Some(class);
                    vec![s2]
                }
            },
            Pat::Node(op, kids) => {
                let mut out = vec![];
                for n in &self.classes[&class].nodes {
                    if n.op != *op || n.kids.len() != kids.len() {
                        continue;
                    }
                    let mut cur = vec![s.clone()];
                    for (kp, &kc) in kids.iter().zip(&n.kids) {
                        let kc = self.find(kc);
                        let mut next = vec![];
                        for sub in &cur {
                            next.extend(self.ematch(kp, kc, sub));
                        }
                        cur = next;
                        if cur.is_empty() {
                            break;
                        }
                    }
                    out.extend(cur);
                }
                out
            }
        }
    }

    pub(crate) fn search(&self, r: &Rewrite) -> Vec<(Id, Subst)> {
        let mut out = vec![];
        for &id in self.classes.keys() {
            for s in self.ematch(&r.lhs, id, &vec![None; r.nvars]) {
                out.push((id, s));
            }
        }
        out
    }

    pub(crate) fn instantiate(&mut self, p: &Pat, s: &Subst) -> Id {
        match p {
            Pat::Var(v) => s[*v].unwrap(),
            Pat::Node(op, kids) => {
                let kids = kids.iter().map(|k| self.instantiate(k, s)).collect();
                self.add(ENode { op: *op, kids })
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::egraph::EGraph;
    use crate::lang::parse_term;
    use crate::rules::full_rules;

    #[test]
    fn a_repeated_pattern_variable_must_match_one_class() {
        let sub_self = full_rules()
            .into_iter()
            .find(|r| r.name == "sub-self")
            .unwrap();
        let mut eg = EGraph::default();
        eg.add_term(&parse_term("(- x x)"));
        eg.add_term(&parse_term("(- x y)"));
        eg.rebuild();
        assert_eq!(
            eg.search(&sub_self).len(),
            1,
            "only (- x x) matches (- ?a ?a)"
        );
    }
}
