//! Stage 3: stratification. An edge of the predicate graph is STRICT when it goes through `not` or an aggregate; a
//! strict edge on a cycle is rejected, otherwise each predicate gets a stratum by relaxation.

use std::collections::HashMap;

use crate::program::{Lit, Program, Rule};

fn strict_edges(r: &Rule) -> Vec<(String, bool)> {
    r.body
        .iter()
        .filter_map(|l| match l {
            Lit::Pos(a) => Some((a.pred.clone(), r.agg.is_some())),
            Lit::Neg(a) => Some((a.pred.clone(), true)),
            Lit::Neq(..) => None,
        })
        .collect()
}
pub(crate) fn stratify(p: &Program) -> Result<HashMap<String, usize>, String> {
    let mut preds: Vec<String> = vec![];
    let id = |s: &str, preds: &mut Vec<String>| -> usize {
        preds.iter().position(|x| x == s).unwrap_or_else(|| {
            preds.push(s.to_string());
            preds.len() - 1
        })
    };
    let mut edges = vec![]; // (body, head, strict)
    for r in &p.rules {
        let h = id(&r.head.pred, &mut preds);
        for (b, strict) in strict_edges(r) {
            let b = id(&b, &mut preds);
            edges.push((b, h, strict));
        }
    }
    for (f, _) in &p.facts {
        id(f, &mut preds);
    }
    let n = preds.len();
    let mut reach = vec![vec![false; n]; n]; // reach[x][y]: x depends (transitively) on y
    for &(b, h, _) in &edges {
        reach[h][b] = true;
    }
    for k in 0..n {
        for i in 0..n {
            for j in 0..n {
                if reach[i][k] && reach[k][j] {
                    reach[i][j] = true;
                }
            }
        }
    }
    for &(b, h, strict) in &edges {
        if strict && (b == h || reach[b][h]) {
            return Err(format!(
                "not stratifiable: `{}` depends on `{}` through negation/aggregation inside a recursive cycle",
                preds[h], preds[b]
            ));
        }
    }
    let mut s = vec![0usize; n];
    for _ in 0..=n + 1 {
        let mut changed = false;
        for &(b, h, strict) in &edges {
            let want = s[b] + strict as usize;
            if s[h] < want {
                s[h] = want;
                changed = true;
            }
        }
        if !changed {
            return Ok(preds.into_iter().zip(s).collect());
        }
    }
    Err("stratum relaxation did not converge".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parser::parse;

    #[test]
    fn negation_puts_a_predicate_in_a_higher_stratum() {
        let p = parse("e(1). q(X) :- e(X). r(X) :- e(X), not q(X).").unwrap();
        let s = stratify(&p).unwrap();
        assert!(s["r"] > s["q"], "{s:?}");
    }

    #[test]
    fn recursion_through_negation_is_rejected() {
        let p = parse("e(1). p(X) :- e(X), not p(X).").unwrap();
        assert!(stratify(&p).unwrap_err().contains("not stratifiable"));
        let positive = parse("e(1). p(X) :- e(X), p(X).").unwrap();
        assert!(stratify(&positive).is_ok(), "positive recursion is fine");
    }
}
