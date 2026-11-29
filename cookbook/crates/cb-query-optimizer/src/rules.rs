//! Stage 3b, the rewrite rules, run to a FIXPOINT: constant folding, conjunction splitting, predicate pushdown with
//! join extraction (phase 1), and projection pruning (phase 2).

use std::collections::BTreeMap;

use crate::catalog::{Catalog, ColRef};
use crate::expr::Expr::*;
use crate::expr::{BinOp, Expr, and2, bin, col_refs, etables, eval, or2};
use crate::logical::Logical as L;
use crate::logical::{Logical, bx, lschema, ltables};

/// Whether an expression can only be 0 or 1.
fn is_boolean(e: &Expr) -> bool {
    match e {
        Lit(v) => *v == 0 || *v == 1,
        Bin(op, ..) => !matches!(op, BinOp::Add | BinOp::Mul),
        And(..) | Or(..) | In(..) => true,
        Col(_) => false,
    }
}

/// Constant folding: evaluate literal-only subtrees and simplify AND/OR with 0/1 literals.
/// The folded expression has the same VALUE as the original on every row, not just the same truth: it may sit inside a comparison.
pub(crate) fn fold(e: &Expr) -> Expr {
    match e {
        Bin(op, a, b) => {
            let (a, b) = (fold(a), fold(b));
            if let (Lit(_), Lit(_)) = (&a, &b) {
                Lit(eval(&bin(*op, a, b), &[], &[]))
            } else {
                bin(*op, a, b)
            }
        }
        // `1 AND x` is x only if x is already 0 or 1: AND turns 5 into 1
        And(a, b) => match (fold(a), fold(b)) {
            (Lit(0), _) | (_, Lit(0)) => Lit(0),
            (x @ Lit(_), y @ Lit(_)) => Lit(eval(&and2(x, y), &[], &[])),
            (Lit(1), x) | (x, Lit(1)) if is_boolean(&x) => x,
            (x, y) => and2(x, y),
        },
        Or(a, b) => match (fold(a), fold(b)) {
            (Lit(1), _) | (_, Lit(1)) => Lit(1),
            (x @ Lit(_), y @ Lit(_)) => Lit(eval(&or2(x, y), &[], &[])),
            (Lit(0), x) | (x, Lit(0)) if is_boolean(&x) => x,
            (x, y) => or2(x, y),
        },
        In(x, vs) => match fold(x) {
            // through eval, because NULL is in no list, not even in one that holds NULL
            Lit(v) => Lit(eval(&In(Box::new(Lit(v)), vs.clone()), &[], &[])),
            x => In(Box::new(x), vs.clone()),
        },
        other => other.clone(),
    }
}

type Rule = fn(&Logical, &Catalog) -> Option<Logical>;

fn r_fold(l: &Logical, _: &Catalog) -> Option<Logical> {
    match l {
        L::Filter(p, x) => match fold(p) {
            Lit(1) => Some((**x).clone()),
            f if f != *p => Some(L::Filter(f, x.clone())),
            _ => None,
        },
        L::Join(p, a, b) => match fold(p) {
            Lit(1) => Some(L::Cross(a.clone(), b.clone())),
            f if f != *p => Some(L::Join(f, a.clone(), b.clone())),
            _ => None,
        },
        _ => None,
    }
}

/// Filter(a AND b) -> Filter(a, Filter(b)): each conjunct can now move independently.
fn r_split(l: &Logical, _: &Catalog) -> Option<Logical> {
    match l {
        L::Filter(And(a, b), x) => Some(L::Filter(
            (**a).clone(),
            bx(L::Filter((**b).clone(), x.clone())),
        )),
        _ => None,
    }
}

/// Predicate pushdown through joins + join-predicate extraction: a filter over a cross product that mentions both sides becomes a Join predicate.
fn r_pushdown(l: &Logical, _: &Catalog) -> Option<Logical> {
    let L::Filter(p, x) = l else { return None };
    let tp = etables(p);
    let (a, b, q) = match &**x {
        L::Cross(a, b) => (a, b, None),
        L::Join(q, a, b) => (a, b, Some(q)),
        _ => return None,
    };
    let rebuild = |a: Logical, b: Logical, pred: Option<Expr>| match pred {
        Some(e) => L::Join(e, bx(a), bx(b)),
        None => L::Cross(bx(a), bx(b)),
    };
    let keep = q.cloned();
    Some(if tp & !ltables(a) == 0 {
        rebuild(L::Filter(p.clone(), a.clone()), (**b).clone(), keep)
    } else if tp & !ltables(b) == 0 {
        rebuild((**a).clone(), L::Filter(p.clone(), b.clone()), keep)
    } else {
        L::Join(
            match keep {
                Some(q) => and2(q, p.clone()),
                None => p.clone(),
            },
            a.clone(),
            b.clone(),
        )
    })
}

/// Wrap `x` in a Project keeping only the needed columns (None if nothing would be dropped or it is already a Project).
pub(crate) fn narrow(x: &Logical, need: &[ColRef], cat: &Catalog) -> Option<Logical> {
    if matches!(x, L::Project(..)) {
        return None;
    }
    let sch = lschema(x, cat);
    let keep: Vec<ColRef> = sch.iter().filter(|c| need.contains(c)).copied().collect();
    (keep.len() < sch.len()).then(|| L::Project(keep, bx(x.clone())))
}

/// Projection pruning: below a Project, drop columns nobody above needs (output columns + predicate columns) as early as possible.
fn r_prune(l: &Logical, cat: &Catalog) -> Option<Logical> {
    let L::Project(cols, x) = l else { return None };
    let with = |p: Option<&Expr>| {
        let mut n = cols.clone();
        if let Some(p) = p {
            n.extend(col_refs(p));
        }
        n
    };
    let out = |inner: Logical| Some(L::Project(cols.clone(), bx(inner)));
    match &**x {
        L::Join(p, a, b) => {
            let need = with(Some(p));
            let (na, nb) = (narrow(a, &need, cat), narrow(b, &need, cat));
            if na.is_none() && nb.is_none() {
                return None;
            }
            out(L::Join(
                p.clone(),
                bx(na.unwrap_or((**a).clone())),
                bx(nb.unwrap_or((**b).clone())),
            ))
        }
        L::Cross(a, b) => {
            let need = with(None);
            let (na, nb) = (narrow(a, &need, cat), narrow(b, &need, cat));
            if na.is_none() && nb.is_none() {
                return None;
            }
            out(L::Cross(
                bx(na.unwrap_or((**a).clone())),
                bx(nb.unwrap_or((**b).clone())),
            ))
        }
        L::Filter(p, y) => narrow(y, &with(Some(p)), cat)
            .map(|n| L::Filter(p.clone(), bx(n)))
            .and_then(out),
        _ => None,
    }
}

pub(crate) const PHASE1: [(&str, Rule); 3] = [
    ("constant-fold", r_fold),
    ("split-conjunction", r_split),
    ("pushdown+join-extract", r_pushdown),
];
pub(crate) const PHASE2: [(&str, Rule); 1] = [("projection-prune", r_prune)];

fn map_children(l: &Logical, f: &mut impl FnMut(&Logical) -> Logical) -> Logical {
    match l {
        L::Scan(t) => L::Scan(*t),
        L::Filter(p, x) => L::Filter(p.clone(), bx(f(x))),
        L::Cross(a, b) => L::Cross(bx(f(a)), bx(f(b))),
        L::Join(p, a, b) => L::Join(p.clone(), bx(f(a)), bx(f(b))),
        L::Project(c, x) => L::Project(c.clone(), bx(f(x))),
    }
}

/// One bottom-up pass applying at most one rule per node.
fn rewrite_pass(
    l: &Logical,
    rules: &[(&'static str, Rule)],
    cat: &Catalog,
    fired: &mut BTreeMap<&'static str, usize>,
) -> Logical {
    let node = map_children(l, &mut |c| rewrite_pass(c, rules, cat, fired));
    for (name, rule) in rules {
        if let Some(n) = rule(&node, cat) {
            *fired.entry(name).or_default() += 1;
            return n;
        }
    }
    node
}

/// The rule engine: repeat passes until the plan stops changing (a FIXPOINT). Every rule strictly moves work down or removes work, so it terminates.
pub(crate) fn rewrite(
    l: &Logical,
    rules: &[(&'static str, Rule)],
    cat: &Catalog,
    fired: &mut BTreeMap<&'static str, usize>,
) -> Logical {
    let mut cur = l.clone();
    loop {
        let next = rewrite_pass(&cur, rules, cat, fired);
        if next == cur {
            return cur;
        }
        cur = next;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::{make_db, spec};
    use crate::logical::{Query, naive_logical};

    #[test]
    fn folding_removes_constant_work() {
        assert_eq!(fold(&bin(BinOp::Add, Lit(100), Lit(50))), Lit(150));
        let always = and2(
            bin(BinOp::Eq, Lit(1), Lit(1)),
            bin(BinOp::Gt, Col(ColRef { t: 0, c: 0 }), Lit(3)),
        );
        assert_eq!(
            fold(&always),
            bin(BinOp::Gt, Col(ColRef { t: 0, c: 0 }), Lit(3))
        );
    }

    #[test]
    fn pushdown_turns_a_filtered_cross_product_into_a_join_and_stops_at_a_fixpoint() {
        let db = make_db(vec![
            spec("a", &["id"], &[], vec![vec![1]]),
            spec("b", &["a_id", "v"], &[], vec![vec![1, 2]]),
        ]);
        let pred = and2(
            bin(
                BinOp::Eq,
                Col(ColRef { t: 0, c: 0 }),
                Col(ColRef { t: 1, c: 0 }),
            ),
            bin(BinOp::Gt, Col(ColRef { t: 1, c: 1 }), Lit(0)),
        );
        let q = Query {
            tables: vec![0, 1],
            pred,
            out: vec![ColRef { t: 1, c: 1 }],
        };
        let mut fired = BTreeMap::new();
        let once = rewrite(&naive_logical(&q), &PHASE1, &db.cat, &mut fired);
        let L::Project(_, top) = &once else {
            panic!("{once:?}")
        };
        let L::Join(_, _, right) = &**top else {
            panic!("expected a join: {top:?}")
        };
        assert!(
            matches!(&**right, L::Filter(_, _)),
            "the filter on b sank to b's side: {right:?}"
        );
        assert!(fired["pushdown+join-extract"] > 0);
        let mut again = BTreeMap::new();
        assert_eq!(rewrite(&once, &PHASE1, &db.cat, &mut again), once);
        assert!(again.is_empty(), "a fixpoint: no rule fires a second time");
    }
}
