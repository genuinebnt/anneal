//! The rewrite rules. Each is `fn(&mut Select) -> bool` (true = it changed something) and looks at one box only, so
//! every rule can be tested on its own. The scheduler groups them into classes: simplify, restructure, predicates,
//! eliminate. The last rule is broken on purpose, to show the termination guard.

use std::collections::HashMap;

use crate::exec::{Env, holds};
use crate::qgm::{Expr, Kind, Op, Pred, QBox, Quant, Select, col, eq, kc, subst_select};

fn count_mentions(ps: &[Pred], id: usize) -> usize {
    ps.iter().filter(|p| p.mentions(id)).count()
}
/// How many places (WHERE, head, other quantifiers' ON) read quantifier `id`.
fn refs(s: &Select, id: usize) -> usize {
    count_mentions(&s.preds, id)
        + s.head.iter().filter(|e| e.mentions(id)).count()
        + s.quants
            .iter()
            .map(|q| count_mentions(&q.on, id))
            .sum::<usize>()
}
fn has_pred(ps: &[Pred], p: &Pred) -> bool {
    ps.iter().any(|x| x.same(p))
}

fn fold(p: &Pred) -> Pred {
    let Pred::Cmp(op, a, b) = p else {
        return p.clone();
    };
    if let (Expr::Const(x), Expr::Const(y)) = (a, b) {
        let t = match op {
            Op::Eq => x == y,
            Op::Ne => x != y,
            Op::Lt => x < y,
        };
        return if t { Pred::True } else { Pred::False };
    }
    // x <> x and x < x are never true (NULL gives unknown), but x = x is NOT folded: it is false for NULL.
    if a == b && matches!(op, Op::Ne | Op::Lt) {
        return Pred::False;
    }
    p.clone()
}

pub(crate) fn rule_const_fold(s: &mut Select) -> bool {
    let mut out: Vec<Pred> = vec![];
    for p in &s.preds {
        let f = fold(p);
        if f != Pred::True && !out.contains(&f) {
            out.push(f);
        }
    }
    if out.contains(&Pred::False) {
        out = vec![Pred::False];
    }
    let changed = out != s.preds;
    s.preds = out;
    changed
}

/// `col op const` (or the mirrored form for symmetric operators) as (column, op, const).
fn col_const(p: &Pred) -> Option<(Expr, Op, i64)> {
    match p {
        Pred::Cmp(op, c @ Expr::Col(..), Expr::Const(k)) => Some((c.clone(), *op, *k)),
        Pred::Cmp(op, Expr::Const(k), c @ Expr::Col(..)) if *op != Op::Lt => {
            Some((c.clone(), *op, *k))
        }
        _ => None,
    }
}
pub(crate) fn rule_contradiction(s: &mut Select) -> bool {
    if s.preds == [Pred::False] {
        return false;
    }
    let mut known: Vec<(Expr, i64)> = vec![];
    for p in &s.preds {
        if let Some((c, Op::Eq, k)) = col_const(p) {
            known.push((c, k));
        }
    }
    let dead = s.preds.iter().any(|p| match col_const(p) {
        Some((c, op, m)) => known.iter().any(|(kc_, k)| {
            *kc_ == c && !holds(&Pred::Cmp(op, Expr::Const(*k), Expr::Const(m)), &Env::new())
        }),
        None => false,
    });
    if dead {
        s.preds = vec![Pred::False];
    }
    dead
}

/// A box that can never produce a row drops its inputs (keeping its arity), so the executor never scans them.
pub(crate) fn rule_empty_collapse(s: &mut Select) -> bool {
    if s.preds == [Pred::False] && !s.quants.is_empty() {
        s.quants.clear();
        s.head = vec![Expr::Const(0); s.head.len()];
        return true;
    }
    false
}

pub(crate) fn rule_view_merge(s: &mut Select) -> bool {
    let target = s.quants.iter().position(|q| {
        q.kind == Kind::ForEach
            && matches!(&q.input, QBox::Select(v) if v.quants.iter().all(|x| x.kind == Kind::ForEach) && (!v.distinct || s.distinct))
    });
    let Some(i) = target else { return false };
    let on = std::mem::take(&mut s.quants[i].on);
    s.preds.extend(on);
    let q = s.quants.remove(i);
    let QBox::Select(v) = q.input else {
        unreachable!()
    };
    let head = v.head.clone();
    // Consumers of the view column c now read the view's defining expression instead.
    subst_select(s, &|qq, c| (qq == q.id).then(|| head[c].clone()));
    s.preds.extend(v.preds);
    for (k, vq) in v.quants.into_iter().enumerate() {
        s.quants.insert(i + k, vq);
    }
    true
}

pub(crate) fn rule_exists_to_join(s: &mut Select) -> bool {
    for i in 0..s.quants.len() {
        let q = &s.quants[i];
        if q.kind != Kind::Exists {
            continue;
        }
        // Equality on the key of a base table: at most one match per outer row, so the join cannot multiply rows.
        let key_eq = |a: &Expr, b: &Expr| *a == Expr::Col(q.id, 0) && !b.mentions(q.id);
        let unique = matches!(q.input, QBox::Base(_))
            && q.on
                .iter()
                .any(|p| matches!(p, Pred::Cmp(Op::Eq, a, b) if key_eq(a, b) || key_eq(b, a)));
        if unique || s.distinct {
            let on = std::mem::take(&mut s.quants[i].on);
            s.quants[i].kind = Kind::ForEach;
            s.preds.extend(on);
            return true;
        }
    }
    false
}

pub(crate) fn rule_oj_simplify(s: &mut Select) -> bool {
    for i in 0..s.quants.len() {
        let id = s.quants[i].id;
        // A comparison involving a column of the null-supplying side is unknown on padded rows, so the WHERE clause throws those rows away.
        if s.quants[i].kind == Kind::LeftOuter && s.preds.iter().any(|p| p.mentions(id)) {
            let on = std::mem::take(&mut s.quants[i].on);
            s.quants[i].kind = Kind::ForEach;
            s.preds.extend(on);
            return true;
        }
    }
    false
}

fn node_id(nodes: &mut Vec<Expr>, parent: &mut Vec<usize>, e: &Expr) -> usize {
    nodes.iter().position(|n| n == e).unwrap_or_else(|| {
        nodes.push(e.clone());
        parent.push(nodes.len() - 1);
        nodes.len() - 1
    })
}
fn find(parent: &[usize], mut x: usize) -> usize {
    while parent[x] != x {
        x = parent[x];
    }
    x
}
pub(crate) fn rule_transitive(s: &mut Select) -> bool {
    let (mut nodes, mut parent) = (vec![], vec![]);
    for p in s.preds.clone() {
        if let Pred::Cmp(Op::Eq, a, b) = p {
            let (ia, ib) = (
                node_id(&mut nodes, &mut parent, &a),
                node_id(&mut nodes, &mut parent, &b),
            );
            let (ra, rb) = (find(&parent, ia), find(&parent, ib));
            parent[ra] = rb;
        }
    }
    let mut classes: HashMap<usize, Vec<Expr>> = HashMap::new();
    for (i, n) in nodes.iter().enumerate() {
        classes.entry(find(&parent, i)).or_default().push(n.clone());
    }
    let mut added = vec![];
    for members in classes.values() {
        let cols: Vec<&Expr> = members
            .iter()
            .filter(|m| matches!(m, Expr::Col(..)))
            .collect();
        if let Some(k) = members.iter().find(|m| matches!(m, Expr::Const(_))) {
            // The class is pinned to a constant: every column in it equals that constant.
            added.extend(cols.iter().map(|c| eq((*c).clone(), k.clone())));
        } else {
            for (i, a) in cols.iter().enumerate() {
                added.extend(cols[i + 1..].iter().map(|b| eq((*a).clone(), (*b).clone())));
            }
        }
    }
    let mut changed = false;
    for p in added {
        if !has_pred(&s.preds, &p) {
            s.preds.push(p);
            changed = true;
        }
    }
    changed
}

pub(crate) fn rule_pull_up(s: &mut Select) -> bool {
    let mut adds = vec![];
    for q in s.quants.iter().filter(|q| q.kind == Kind::ForEach) {
        let QBox::Select(v) = &q.input else { continue };
        for p in &v.preds {
            if let Pred::Cmp(Op::Eq, a @ Expr::Col(..), Expr::Const(k)) = p
                && let Some(j) = v.head.iter().position(|h| h == a)
            {
                adds.push(eq(col(q.id, j), kc(*k)));
            }
        }
    }
    let mut changed = false;
    for p in adds {
        if !has_pred(&s.preds, &p) {
            s.preds.push(p);
            changed = true;
        }
    }
    changed
}

pub(crate) fn rule_push_down(s: &mut Select) -> bool {
    let mut changed = false;
    let mut i = 0;
    while i < s.preds.len() {
        let p = s.preds[i].clone();
        let qs = p.quants();
        let target = (qs.len() == 1)
            .then(|| {
                s.quants.iter().position(|q| {
                    q.id == qs[0] && q.kind == Kind::ForEach && matches!(q.input, QBox::Select(_))
                })
            })
            .flatten();
        if let Some(t) = target {
            let qid = qs[0];
            let QBox::Select(v) = &mut s.quants[t].input else {
                unreachable!()
            };
            let moved = fold(&p.subst(&|qq, c| (qq == qid).then(|| v.head[c].clone())));
            // A TRUE result (the view column is that very constant) is left in place: dropping it would let transitive closure re-derive it forever.
            if moved != Pred::True && !has_pred(&v.preds, &moved) {
                v.preds.push(moved);
                s.preds.remove(i);
                changed = true;
                continue;
            }
        }
        i += 1;
    }
    changed
}

pub(crate) fn rule_self_join_elim(s: &mut Select) -> bool {
    for j in 0..s.quants.len() {
        for i in 0..j {
            let (qi, qj) = (&s.quants[i], &s.quants[j]);
            let same_base =
                matches!((&qi.input, &qj.input), (QBox::Base(a), QBox::Base(b)) if a == b);
            if !(same_base && qi.kind == Kind::ForEach && qj.kind == Kind::ForEach) {
                continue;
            }
            let key_pred = eq(col(qi.id, 0), col(qj.id, 0));
            let Some(pi) = s.preds.iter().position(|p| p.same(&key_pred)) else {
                continue;
            };
            // Same key on the same table is the same row: the second quantifier is a duplicate of the first.
            let (keep, drop) = (qi.id, qj.id);
            s.preds.remove(pi);
            s.quants.remove(j);
            subst_select(s, &|q, c| (q == drop).then(|| col(keep, c)));
            return true;
        }
    }
    false
}

pub(crate) fn rule_fk_join_elim(s: &mut Select) -> bool {
    for pi in 0..s.preds.len() {
        let Pred::Cmp(Op::Eq, a, b) = s.preds[pi].clone() else {
            continue;
        };
        for (x, y) in [(&a, &b), (&b, &a)] {
            // x = child.fk, y = parent.key
            let (Expr::Col(ca, fc), Expr::Col(pb, 0)) = (x, y) else {
                continue;
            };
            let find_q = |id: usize| {
                s.quants
                    .iter()
                    .position(|q| q.id == id && q.kind == Kind::ForEach)
            };
            let (Some(ia), Some(ib)) = (find_q(*ca), find_q(*pb)) else {
                continue;
            };
            let (QBox::Base(ta), QBox::Base(tb)) = (&s.quants[ia].input, &s.quants[ib].input)
            else {
                continue;
            };
            // Exactly one parent row exists for each child row (NOT NULL FK + referential integrity), and nothing else reads the parent.
            if ta.fk(*fc) == Some(*tb) && refs(s, *pb) == 1 && s.quants[ib].on.is_empty() {
                s.preds.remove(pi);
                s.quants.remove(ib);
                return true;
            }
        }
    }
    false
}

pub(crate) fn rule_distinct_elim(s: &mut Select) -> bool {
    if !s.distinct {
        return false;
    }
    let pinned = |id: usize| {
        s.preds.iter().any(|p| matches!(p, Pred::Cmp(Op::Eq, a, b)
            if (*a == Expr::Col(id, 0) && matches!(b, Expr::Const(_))) || (*b == Expr::Col(id, 0) && matches!(a, Expr::Const(_)))))
    };
    // A quantifier is "identified" when the head determines its row: it exports its key (or it is pinned to one key by a constant), or it is a DISTINCT view whose
    // every column is exported. If all quantifiers are identified, equal head rows imply the same row combination, so no duplicates can exist.
    let identified = |q: &Quant| match &q.input {
        QBox::Base(_) => s.head.contains(&Expr::Col(q.id, 0)) || pinned(q.id),
        QBox::Select(v) => {
            v.distinct && (0..q.input.arity()).all(|c| s.head.contains(&Expr::Col(q.id, c)))
        }
    };
    let unique = s
        .quants
        .iter()
        .filter(|q| matches!(q.kind, Kind::ForEach | Kind::LeftOuter))
        .all(identified);
    if unique {
        s.distinct = false;
    }
    unique
}

/// A deliberately broken rule that swaps the sides of every equality and always claims progress: the scheduler's guard must catch it.
pub(crate) fn rule_bad_flip(s: &mut Select) -> bool {
    let mut any = false;
    for p in &mut s.preds {
        if let Pred::Cmp(Op::Eq, a, b) = p {
            std::mem::swap(a, b);
            any = true;
        }
    }
    any
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::qgm::{Table, base, cmp, quant};

    fn one_table(preds: Vec<Pred>) -> Select {
        Select {
            quants: vec![quant(1, Kind::ForEach, vec![], base(Table::E))],
            preds,
            head: vec![col(1, 0)],
            distinct: false,
        }
    }

    #[test]
    fn x_equals_x_is_not_folded_because_null_is_not_equal_to_itself() {
        assert_eq!(fold(&eq(col(1, 2), col(1, 2))), eq(col(1, 2), col(1, 2)));
        assert_eq!(fold(&cmp(Op::Lt, col(1, 2), col(1, 2))), Pred::False);
        assert_eq!(fold(&cmp(Op::Lt, kc(1), kc(2))), Pred::True);
    }

    #[test]
    fn contradictory_constants_make_the_box_false_and_then_empty() {
        let mut s = one_table(vec![eq(col(1, 1), kc(1)), cmp(Op::Lt, kc(5), col(1, 1))]);
        assert!(
            !rule_contradiction(&mut s),
            "1 < 5 is consistent with = 1 only in the other order"
        );
        let mut s = one_table(vec![eq(col(1, 1), kc(1)), eq(col(1, 1), kc(2))]);
        assert!(rule_contradiction(&mut s));
        assert_eq!(s.preds, vec![Pred::False]);
        assert!(rule_empty_collapse(&mut s));
        assert!(s.quants.is_empty() && s.head == vec![kc(0)]);
    }

    #[test]
    fn transitive_closure_pins_every_column_of_a_class_to_its_constant() {
        let mut s = one_table(vec![eq(col(1, 0), col(1, 1)), eq(col(1, 1), kc(5))]);
        assert!(rule_transitive(&mut s));
        assert!(has_pred(&s.preds, &eq(col(1, 0), kc(5))));
        assert!(!rule_transitive(&mut s), "a second run finds nothing new");
    }
}
