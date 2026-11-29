//! Or-expansion and the oracle. `naive_match` runs the definition of `match` literally: arms in order, alternatives in
//! order, the first one that matches and passes its guard. Every compiler is checked against it.

use crate::types::{Arm, Bindings, Outcome, Pat, Value};

// ---------------------------------------------------------------- or-expansion and the naive oracle

/// All or-free versions of `p`, in left-to-right priority order.
pub(crate) fn expand(p: &Pat) -> Vec<Pat> {
    match p {
        Pat::Or(alts) => alts.iter().flat_map(expand).collect(),
        Pat::Ctor(c, args) => {
            let mut out = vec![vec![]];
            for a in args {
                let choices = expand(a);
                out = out
                    .iter()
                    .flat_map(|pre: &Vec<Pat>| {
                        choices
                            .iter()
                            .map(|ch| [pre.clone(), vec![ch.clone()]].concat())
                    })
                    .collect();
            }
            out.into_iter().map(|args| Pat::Ctor(*c, args)).collect()
        }
        other => vec![other.clone()],
    }
}
/// Match an or-free pattern, collecting bindings.
pub(crate) fn match_simple(p: &Pat, v: &Value, b: &mut Bindings) -> bool {
    match (p, v) {
        (Pat::Wild, _) => true,
        (Pat::Bind(x), _) => {
            b.push((*x, v.clone()));
            true
        }
        (Pat::Ctor(c, ps), Value::C(d, vs)) => {
            c == d && ps.iter().zip(vs).all(|(p, v)| match_simple(p, v, b))
        }
        (Pat::Range(lo, hi), Value::I(k)) => lo <= k && k <= hi,
        _ => panic!("ill-typed pattern {p:?} against {v:?}"),
    }
}
/// The definition of `match`: arms in order, alternatives in order, first one that matches and passes its guard.
pub(crate) fn naive_match(arms: &[Arm], v: &Value) -> Outcome {
    for (i, arm) in arms.iter().enumerate() {
        for alt in expand(&arm.pat) {
            let mut b = vec![];
            if match_simple(&alt, v, &mut b) && arm.guard.is_none_or(|g| g.holds(&b)) {
                return Some((i, b));
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn or_patterns_expand_leftmost_alternative_first() {
        let p = Pat::Ctor(
            0,
            vec![
                Pat::Or(vec![Pat::Range(1, 1), Pat::Range(2, 2)]),
                Pat::Or(vec![Pat::Wild, Pat::Bind(3)]),
            ],
        );
        let got = expand(&p);
        assert_eq!(got.len(), 4);
        assert_eq!(got[0], Pat::Ctor(0, vec![Pat::Range(1, 1), Pat::Wild]));
        assert_eq!(got[1], Pat::Ctor(0, vec![Pat::Range(1, 1), Pat::Bind(3)]));
        assert_eq!(got[2], Pat::Ctor(0, vec![Pat::Range(2, 2), Pat::Wild]));
    }

    #[test]
    fn the_first_matching_arm_wins_and_reports_its_bindings() {
        let arms = [
            Arm {
                pat: Pat::Range(5, 9),
                guard: None,
            },
            Arm {
                pat: Pat::Bind(1),
                guard: None,
            },
            Arm {
                pat: Pat::Wild,
                guard: None,
            },
        ];
        assert_eq!(naive_match(&arms, &Value::I(7)), Some((0, vec![])));
        assert_eq!(
            naive_match(&arms, &Value::I(2)),
            Some((1, vec![(1, Value::I(2))]))
        );
    }
}
