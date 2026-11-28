//! Stage 5a, the join graph: the base tables with their own filters, the join predicates as edges with their
//! selectivity, and the context the search works in (leaf plans and the cardinality of every subset).

use crate::catalog::{Catalog, ColRef};
use crate::expr::{Expr, conjuncts, etables};
use crate::logical::Logical as L;
use crate::logical::{Logical, lschema};
use crate::physical::{Plan, PlanSet, join_candidates, leaf_plans};

pub(crate) struct Edge {
    e: Expr,
    pub(crate) mask: u32,
    sel: f64,
}
pub(crate) struct Graph {
    leaves: Vec<(usize, Vec<Expr>)>,
    pub(crate) edges: Vec<Edge>,
    pub(crate) out: Vec<ColRef>,
}

fn base_table(l: &Logical) -> Option<usize> {
    match l {
        L::Scan(t) => Some(*t),
        L::Filter(_, x) | L::Project(_, x) => base_table(x),
        _ => None,
    }
}

pub(crate) fn collect(l: &Logical, leaves: &mut Vec<(usize, Vec<Expr>)>, preds: &mut Vec<Expr>) {
    match l {
        L::Scan(t) => leaves.push((*t, vec![])),
        L::Project(_, x) => collect(x, leaves, preds),
        L::Filter(p, x) if base_table(x).is_some() => {
            collect(x, leaves, preds);
            leaves.last_mut().unwrap().1.extend(conjuncts(p));
        }
        L::Filter(p, x) => {
            preds.extend(conjuncts(p));
            collect(x, leaves, preds);
        }
        L::Cross(a, b) => {
            collect(a, leaves, preds);
            collect(b, leaves, preds);
        }
        L::Join(p, a, b) => {
            preds.extend(conjuncts(p));
            collect(a, leaves, preds);
            collect(b, leaves, preds);
        }
    }
}

/// Flatten a rewritten plan into a join graph: nodes = tables with their local filters, hyperedges = multi-table predicates with their selectivity.
pub(crate) fn build_graph(l: &Logical, cat: &Catalog) -> Graph {
    let (out, body) = match l {
        L::Project(c, x) => (c.clone(), &**x),
        _ => (lschema(l, cat), l),
    };
    let (mut leaves, mut preds) = (Vec::new(), Vec::new());
    collect(body, &mut leaves, &mut preds);
    let leaf_of = |t: usize| leaves.iter().position(|(lt, _)| *lt == t).unwrap();
    let mut edges = Vec::new();
    let mut local: Vec<(usize, Expr)> = Vec::new();
    for p in preds {
        let tm = etables(&p);
        let mask = (0..32)
            .filter(|t| tm >> t & 1 == 1)
            .fold(0u32, |m, t| m | 1 << leaf_of(t));
        if mask.count_ones() <= 1 {
            local.push((
                if mask == 0 {
                    0
                } else {
                    mask.trailing_zeros() as usize
                },
                p,
            ));
        } else {
            edges.push(Edge {
                sel: cat.sel(&p),
                e: p,
                mask,
            });
        }
    }
    for (i, p) in local {
        leaves[i].1.push(p);
    }
    Graph { leaves, edges, out }
}

pub(crate) struct Ctx<'a> {
    pub(crate) g: &'a Graph,
    pub(crate) leaf: Vec<Vec<Plan>>,
    pub(crate) card: Vec<f64>,
}

impl<'a> Ctx<'a> {
    pub(crate) fn new(cat: &'a Catalog, g: &'a Graph) -> Self {
        let leaf: Vec<Vec<Plan>> = g
            .leaves
            .iter()
            .map(|(t, c)| leaf_plans(cat, *t, c))
            .collect();
        // card(S) = product of leaf cardinalities * product of selectivities of edges fully inside S. Depends only on the SET, so every plan
        // for S (any order, any operator) has the same output size: costs are comparable.
        let card = (0..1u32 << leaf.len())
            .map(|m| {
                let rows: f64 = (0..leaf.len())
                    .filter(|i| m >> i & 1 == 1)
                    .map(|i| leaf[i][0].rows)
                    .product();
                g.edges
                    .iter()
                    .filter(|e| e.mask & !m == 0)
                    .fold(rows, |r, e| r * e.sel)
            })
            .collect();
        Ctx { g, leaf, card }
    }

    /// Join every plan in `a` (outer, set s1) with every plan in `b` (inner, set s2). Skipped when no predicate connects them (a CROSS PRODUCT) unless allowed.
    pub(crate) fn join_sets(
        &self,
        s1: u32,
        a: &PlanSet,
        s2: u32,
        b: &PlanSet,
        cross: bool,
        acc: &mut PlanSet,
    ) {
        let mask = s1 | s2;
        let preds: Vec<Expr> = self
            .g
            .edges
            .iter()
            .filter(|e| e.mask & !mask == 0 && e.mask & !s1 != 0 && e.mask & !s2 != 0)
            .map(|e| e.e.clone())
            .collect();
        if preds.is_empty() && !cross {
            return;
        }
        for pa in a.0.values() {
            for pb in b.0.values() {
                join_candidates(pa, pb, &preds, self.card[mask as usize])
                    .into_iter()
                    .for_each(|p| acc.insert(p));
            }
        }
    }
}
