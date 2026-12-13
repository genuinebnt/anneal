//! Coverage-guided mutation: a query that reaches a new feature joins the corpus and is mutated further, the AFL
//! idea at the level of query plans.

use crate::corpus::{Rng, gen_db_nonempty, gen_pred, gen_query, gen_scalar};
use crate::engine::{Bug, Engine};
use crate::sql::{Coverage, Expr, Op, Select};

fn mutate_expr(r: &mut Rng, e: &Expr, joined: bool) -> Expr {
    if r.below(4) == 0 {
        return match r.below(4) {
            0 => Expr::Not(Box::new(e.clone())),
            1 => Expr::IsNull(Box::new(e.clone())),
            2 => Expr::Bin(
                Op::And,
                Box::new(e.clone()),
                Box::new(gen_pred(r, joined, 1)),
            ),
            _ => gen_pred(r, joined, 2),
        };
    }
    match e {
        Expr::Bin(o, a, b) if r.below(2) == 0 => {
            Expr::Bin(*o, Box::new(mutate_expr(r, a, joined)), b.clone())
        }
        Expr::Bin(o, a, b) => Expr::Bin(*o, a.clone(), Box::new(mutate_expr(r, b, joined))),
        Expr::Not(a) => Expr::Not(Box::new(mutate_expr(r, a, joined))),
        Expr::IsNull(a) => Expr::IsNull(Box::new(mutate_expr(r, a, joined))),
        _ => gen_scalar(r, joined),
    }
}
/// Returns (features covered, corpus size). With `guided`, inputs that add a feature are kept and mutated.
pub(crate) fn campaign(seed: u64, budget: usize, guided: bool) -> (Coverage, usize) {
    let mut r = Rng::new(seed);
    let db = gen_db_nonempty(&mut r);
    let (mut seen, mut corpus) = (Coverage::new(), Vec::<Select>::new());
    for _ in 0..budget {
        // The unguided baseline draws from the deliberately shallow generator the guided run starts from.
        let q = if guided && !corpus.is_empty() && r.below(5) > 0 {
            let mut q = corpus[r.below(corpus.len())].clone();
            let joined = q.join.is_some();
            q.filter = Some(mutate_expr(&mut r, q.filter.as_ref().unwrap(), joined));
            if q.filter.as_ref().unwrap().size() > 25 {
                q.filter = Some(gen_pred(&mut r, joined, 1));
            }
            q
        } else {
            let mut q = gen_query(&mut r);
            q.filter = Some(gen_pred(&mut r, q.join.is_some(), 1));
            q
        };
        let mut cov = Coverage::new();
        db.select(&q, Engine::Optimised(Bug::None), &mut cov)
            .unwrap();
        if cov.iter().any(|f| !seen.contains(f)) {
            seen.extend(cov);
            corpus.push(q);
        }
    }
    (seen, corpus.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_campaign_is_deterministic_and_its_corpus_only_holds_new_coverage() {
        let (a, corpus) = campaign(11, 300, true);
        let (b, again) = campaign(11, 300, true);
        assert_eq!((a.len(), corpus), (b.len(), again));
        assert!(corpus > 0 && corpus <= a.len());
    }
}
