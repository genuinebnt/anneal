//! Usefulness: is there a value matched by `q` and by no row of `P`? It gives both warnings: a missing case (with a
//! witness pattern) and redundant arms. Guarded arms cover nothing. Also printing patterns the way rustc does.

use crate::matrix::{Matrix, Row, segments};
use crate::naive::expand;
use crate::types::{Arm, Pat, TYPES, TyDef, TyId, ctors};

// ---------------------------------------------------------------- usefulness (exhaustiveness and redundancy)

/// P is a list of or-free rows over the columns `tys`. Returns a witness vector matched by `q` and by no row of P.
/// The witness may contain wildcards: then EVERY instance of it is unmatched.
fn useful(tys: &[TyId], p: &[Vec<Pat>], q: &[Pat]) -> Option<Vec<Pat>> {
    let Some(head) = q.first() else {
        return p.is_empty().then(Vec::new);
    };
    let matrix = Matrix {
        cols: tys.iter().map(|t| (vec![], *t)).collect(),
        rows: p
            .iter()
            .map(|r| Row {
                pats: r.clone(),
                binds: vec![],
                arm: 0,
                guard: None,
            })
            .collect(),
    };
    let rows_of = |m: &Matrix| -> Vec<Vec<Pat>> { m.rows.iter().map(|r| r.pats.clone()).collect() };
    let tys_of = |m: &Matrix| -> Vec<TyId> { m.cols.iter().map(|c| c.1).collect() };
    // recurse under constructor k, then fold the first `arity` witness columns back into one pattern
    let under_ctor = |k: usize, q_args: Vec<Pat>| -> Option<Vec<Pat>> {
        let arity = q_args.len();
        let s = matrix.specialise_ctor(0, k);
        let mut w = useful(
            &tys_of(&s),
            &rows_of(&s),
            &[q_args, q[1..].to_vec()].concat(),
        )?;
        let args = w.drain(..arity).collect();
        w.insert(0, Pat::Ctor(k, args));
        Some(w)
    };
    let under_segments = |lo: i64, hi: i64| -> Option<Vec<Pat>> {
        segments((lo, hi), &matrix.head_ranges(0))
            .into_iter()
            .find_map(|(seg, _)| {
                let s = matrix.specialise_int(0, seg);
                let mut w = useful(&tys_of(&s), &rows_of(&s), &q[1..])?;
                w.insert(0, Pat::Range(seg.0, seg.1));
                Some(w)
            })
    };
    match head {
        Pat::Or(alts) => alts
            .iter()
            .find_map(|a| useful(tys, p, &[vec![a.clone()], q[1..].to_vec()].concat())),
        Pat::Ctor(k, args) => under_ctor(*k, args.clone()),
        Pat::Range(lo, hi) => under_segments(*lo, *hi),
        Pat::Wild | Pat::Bind(_) => match &TYPES[tys[0]] {
            TyDef::Int(lo, hi) => under_segments(*lo, *hi),
            TyDef::Adt(all) => {
                let heads = matrix.head_ctors(0);
                if heads.len() == all.len() {
                    // complete signature: the missing value, if any, is below one of the constructors
                    (0..all.len()).find_map(|k| under_ctor(k, vec![Pat::Wild; all[k].1.len()]))
                } else {
                    let d = matrix.default_matrix(0);
                    let mut w = useful(&tys_of(&d), &rows_of(&d), &q[1..])?;
                    let missing = (0..all.len())
                        .find(|k| !heads.contains(k))
                        .expect("incomplete signature");
                    let first = if heads.is_empty() {
                        Pat::Wild
                    } else {
                        Pat::Ctor(missing, vec![Pat::Wild; all[missing].1.len()])
                    };
                    w.insert(0, first);
                    Some(w)
                }
            }
        },
    }
}
/// Rows that are guaranteed to win when they match: guarded arms cover nothing.
pub(crate) fn unguarded_rows(arms: &[Arm]) -> Vec<Vec<Pat>> {
    arms.iter()
        .filter(|a| a.guard.is_none())
        .flat_map(|a| expand(&a.pat))
        .map(|p| vec![p])
        .collect()
}
/// None if exhaustive, otherwise a pattern describing values that fall through.
pub(crate) fn missing_case(ty: TyId, arms: &[Arm]) -> Option<Pat> {
    useful(&[ty], &unguarded_rows(arms), &[Pat::Wild]).map(|mut w| w.remove(0))
}
/// Indices of arms that can never be selected.
pub(crate) fn redundant_arms(ty: TyId, arms: &[Arm]) -> Vec<usize> {
    (0..arms.len())
        .filter(|&i| {
            useful(
                &[ty],
                &unguarded_rows(&arms[..i]),
                std::slice::from_ref(&arms[i].pat),
            )
            .is_none()
        })
        .collect()
}
pub(crate) fn show_pat(ty: TyId, p: &Pat) -> String {
    match p {
        Pat::Wild => "_".into(),
        Pat::Bind(x) => format!("x{x}"),
        Pat::Range(a, b) if a == b => a.to_string(),
        Pat::Range(a, b) => format!("{a}..={b}"),
        Pat::Or(a) => format!(
            "({})",
            a.iter()
                .map(|p| show_pat(ty, p))
                .collect::<Vec<_>>()
                .join(" | ")
        ),
        Pat::Ctor(k, args) => {
            let (name, tys) = ctors(ty)[*k];
            if args.is_empty() {
                name.into()
            } else {
                format!(
                    "{name}({})",
                    args.iter()
                        .zip(tys)
                        .map(|(p, t)| show_pat(*t, p))
                        .collect::<Vec<_>>()
                        .join(", ")
                )
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::{Guard, OPT};

    fn arm(pat: Pat) -> Arm {
        Arm { pat, guard: None }
    }

    #[test]
    fn a_missing_constructor_is_the_witness() {
        // match o { None => .., Some(Red) => .. }: Some(Green) is not covered (the first missing colour).
        let arms = [
            arm(Pat::Ctor(0, vec![])),
            arm(Pat::Ctor(1, vec![Pat::Ctor(0, vec![])])),
        ];
        let w = missing_case(OPT, &arms).expect("not exhaustive");
        assert_eq!(show_pat(OPT, &w), "Some(Green)");
    }

    #[test]
    fn an_arm_after_a_catch_all_is_redundant_but_not_after_a_guarded_one() {
        let arms = [arm(Pat::Wild), arm(Pat::Ctor(0, vec![]))];
        assert_eq!(redundant_arms(OPT, &arms), [1]);
        let guarded = [
            Arm {
                pat: Pat::Wild,
                guard: Some(Guard { salt: 3 }),
            },
            arm(Pat::Ctor(0, vec![])),
        ];
        assert!(redundant_arms(OPT, &guarded).is_empty());
    }

    #[test]
    fn patterns_print_like_rust() {
        assert_eq!(
            show_pat(OPT, &Pat::Or(vec![Pat::Ctor(0, vec![]), Pat::Bind(2)])),
            "(None | x2)"
        );
        assert_eq!(show_pat(crate::types::BYTE, &Pat::Range(3, 9)), "3..=9");
    }
}
