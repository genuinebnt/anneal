//! The optimiser: NULL-safe constant folding, and conjuncts ordered by rank = cost / (1 - selectivity), with the
//! selectivity measured on a sample. The unsound `x * 0 -> 0` rule is here too, behind a flag, so the checks can
//! prove that the differential test catches it.

use crate::oracle::oracle_rows;
use crate::plan::{
    Agg, BinOp, Db, Expr, FALSE, Plan, Query, TRUE, V, apply, bin, eval_ref, not3, split,
};

pub(crate) fn fold(e: &Expr, unsound: bool) -> Expr {
    use Expr::*;
    match e {
        Col(_) | Lit(_) => e.clone(),
        Not(a) => match fold(a, unsound) {
            Lit(v) => Lit(not3(v)),
            Not(inner) => *inner,
            a => Not(Box::new(a)),
        },
        IsNull(a) => match fold(a, unsound) {
            Lit(v) => Lit(Some(v.is_none() as i64)),
            a => IsNull(Box::new(a)),
        },
        Bin(op, a, b) => {
            let (a, b) = (fold(a, unsound), fold(b, unsound));
            match (*op, &a, &b) {
                (_, Lit(x), Lit(y)) => Lit(apply(*op, *x, *y)),
                (BinOp::And, Lit(Some(0)), _) | (BinOp::And, _, Lit(Some(0))) => Lit(FALSE),
                (BinOp::Or, Lit(Some(1)), _) | (BinOp::Or, _, Lit(Some(1))) => Lit(TRUE),
                // sound only because the generator (like a type checker) puts boolean operands under AND / OR
                (BinOp::And, Lit(Some(1)), _) | (BinOp::Or, Lit(Some(0)), _) => b,
                (BinOp::And, _, Lit(Some(1))) | (BinOp::Or, _, Lit(Some(0))) => a,
                (BinOp::Mul, Lit(Some(0)), _) | (BinOp::Mul, _, Lit(Some(0))) if unsound => {
                    Lit(Some(0))
                } // BUG: NULL*0 is NULL
                _ => bin(*op, a, b),
            }
        }
    }
}
pub(crate) fn cost(e: &Expr) -> usize {
    match e {
        Expr::Col(_) | Expr::Lit(_) => 1,
        Expr::Bin(_, a, b) => 1 + cost(a) + cost(b),
        Expr::Not(a) | Expr::IsNull(a) => 1 + cost(a),
    }
}
/// Order conjuncts by cost / (fraction rejected), measured on `sample`. For independent predicates this minimises expected cost.
fn order_conjuncts(mut cs: Vec<Expr>, sample: &[Vec<V>]) -> Vec<Expr> {
    let rank = |c: &Expr| {
        let pass = sample.iter().filter(|r| eval_ref(c, r) == TRUE).count();
        let sel = (pass as f64 + 0.5) / (sample.len() as f64 + 1.0);
        cost(c) as f64 / (1.0 - sel).max(1e-6)
    };
    cs.sort_by(|a, b| rank(a).total_cmp(&rank(b)));
    cs
}
#[derive(Clone, Copy)]
pub(crate) struct OptFlags {
    pub(crate) reorder: bool,
    pub(crate) unsound_fold: bool,
}
pub(crate) const OPT: OptFlags = OptFlags {
    reorder: true,
    unsound_fold: false,
};

fn optimize_plan(p: &Plan, db: &Db, o: OptFlags) -> Plan {
    match p {
        Plan::Scan(t) => Plan::Scan(*t),
        Plan::Project(c, es) => Plan::Project(
            Box::new(optimize_plan(c, db, o)),
            es.iter().map(|e| fold(e, o.unsound_fold)).collect(),
        ),
        Plan::Filter(c, e) => {
            let child = optimize_plan(c, db, o);
            // fold each conjunct, drop the ones that became TRUE, then flatten again (folding can expose new ANDs)
            let mut cs: Vec<Expr> = split(&fold(e, o.unsound_fold))
                .into_iter()
                .filter(|c| *c != Expr::Lit(TRUE))
                .collect();
            if o.reorder && cs.len() > 1 {
                let sample = oracle_rows(&child, db, 128); // sample the probe spine only; build sides stay complete
                cs = order_conjuncts(cs, &sample);
            }
            match cs.into_iter().reduce(|a, b| bin(BinOp::And, a, b)) {
                None => child,
                Some(pred) => Plan::Filter(Box::new(child), pred),
            }
        }
        Plan::Join {
            build,
            probe,
            build_key,
            probe_key,
        } => Plan::Join {
            build: Box::new(optimize_plan(build, db, o)),
            probe: Box::new(optimize_plan(probe, db, o)),
            build_key: *build_key,
            probe_key: *probe_key,
        },
    }
}
pub(crate) fn optimize(q: &Query, db: &Db, o: OptFlags) -> Query {
    let agg = q.agg.as_ref().map(|a| Agg {
        group: a.group.clone(),
        aggs: a
            .aggs
            .iter()
            .map(|(f, e)| (*f, fold(e, o.unsound_fold)))
            .collect(),
    });
    Query {
        plan: optimize_plan(&q.plan, db, o),
        agg,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn double_negation_folds_away_and_null_stays_unknown() {
        let x = bin(BinOp::Lt, Expr::Col(0), Expr::Lit(Some(3)));
        let nn = Expr::Not(Box::new(Expr::Not(Box::new(x.clone()))));
        assert_eq!(fold(&nn, false), x);
        assert_eq!(
            fold(&Expr::Not(Box::new(Expr::Lit(None))), false),
            Expr::Lit(None)
        );
        let is_null = Expr::IsNull(Box::new(Expr::Lit(None)));
        assert_eq!(fold(&is_null, false), Expr::Lit(TRUE));
    }

    #[test]
    fn the_cheap_selective_conjunct_is_ordered_first() {
        // costly: four nodes deep and passes almost everything; selective: one comparison that rejects most rows
        let c = Expr::Col;
        let costly = bin(
            BinOp::Ne,
            bin(BinOp::Mod, bin(BinOp::Add, c(0), c(1)), Expr::Lit(Some(97))),
            Expr::Lit(Some(5)),
        );
        let selective = bin(BinOp::Lt, c(1), Expr::Lit(Some(3)));
        let sample: Vec<Vec<V>> = (0..100).map(|i| vec![Some(i), Some(i)]).collect();
        let ordered = order_conjuncts(vec![costly.clone(), selective.clone()], &sample);
        assert_eq!(ordered, vec![selective, costly]);
    }
}
