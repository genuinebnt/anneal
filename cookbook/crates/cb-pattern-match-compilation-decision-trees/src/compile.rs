//! The two compilers. Decision trees pick a column with one of four heuristics and copy rows into every branch; the
//! backtracking automaton groups leading rows and compiles the rest once, as the fallback.

use std::rc::Rc;

use crate::matrix::{Matrix, refutable, segments};
use crate::tree::Tree;
use crate::types::{Pat, TYPES, TyDef};

// ---------------------------------------------------------------- column heuristics and the two compilers

#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Heuristic {
    FirstColumn,
    Necessity,
    SmallBranching,
    NecessityThenBranching,
}
pub(crate) const HEURISTICS: [Heuristic; 4] = [
    Heuristic::FirstColumn,
    Heuristic::Necessity,
    Heuristic::SmallBranching,
    Heuristic::NecessityThenBranching,
];

/// Only columns where the FIRST row needs a test are candidates (any other choice could test something the winning row never needs).
fn choose(m: &Matrix, h: Heuristic) -> usize {
    let candidates = (0..m.cols.len()).filter(|&c| refutable(&m.rows[0].pats[c]));
    let necessity = |c: usize| m.rows.iter().filter(|r| refutable(&r.pats[c])).count() as isize;
    let branching = |c: usize| match &TYPES[m.cols[c].1] {
        TyDef::Int(..) => segments((i64::MIN / 2, i64::MAX / 2), &m.head_ranges(c)).len() as isize,
        TyDef::Adt(all) => {
            let used = m.head_ctors(c).len();
            (used + usize::from(used < all.len())) as isize
        }
    };
    let key = |c: usize| -> (isize, isize) {
        match h {
            Heuristic::FirstColumn => (0, 0),
            Heuristic::Necessity => (-necessity(c), 0),
            Heuristic::SmallBranching => (branching(c), 0),
            Heuristic::NecessityThenBranching => (-necessity(c), branching(c)),
        }
    };
    candidates
        .min_by_key(|&c| key(c))
        .expect("a refutable first row has a candidate column")
}
fn fail() -> Rc<Tree> {
    Rc::new(Tree::Fail)
}
/// Build a switch on column `c`. `sub` compiles a specialised matrix; the default is compiled only if some value can reach it.
fn switch(m: &Matrix, c: usize, sub: &mut dyn FnMut(&Matrix) -> Rc<Tree>) -> Rc<Tree> {
    let (occ, ty) = m.cols[c].clone();
    match &TYPES[ty] {
        TyDef::Adt(all) => {
            let heads = m.head_ctors(c);
            let cases = heads
                .iter()
                .map(|&k| (k, sub(&m.specialise_ctor(c, k))))
                .collect();
            let default = (heads.len() < all.len()).then(|| sub(&m.default_matrix(c)));
            Rc::new(Tree::Switch {
                occ,
                cases,
                default,
            })
        }
        TyDef::Int(lo, hi) => {
            let segs = segments((*lo, *hi), &m.head_ranges(c));
            let cases = segs
                .iter()
                .filter(|s| s.1)
                .map(|&(seg, _)| (seg, sub(&m.specialise_int(c, seg))))
                .collect();
            let default = segs.iter().any(|s| !s.1).then(|| sub(&m.default_matrix(c)));
            Rc::new(Tree::IntSwitch {
                occ,
                cases,
                default,
            })
        }
    }
}
/// The first row needs no more tests: bind its variables. If it has a guard, the rest of the matrix is the fallback.
fn finish(m: &Matrix, rest: &mut dyn FnMut(&Matrix) -> Rc<Tree>) -> Rc<Tree> {
    let r = &m.rows[0];
    let mut binds = r.binds.clone();
    binds.extend(r.pats.iter().zip(&m.cols).filter_map(|(p, (o, _))| {
        if let Pat::Bind(x) = p {
            Some((*x, o.clone()))
        } else {
            None
        }
    }));
    match r.guard {
        None => Rc::new(Tree::Leaf { arm: r.arm, binds }),
        Some(g) => {
            let below = Matrix {
                cols: m.cols.clone(),
                rows: m.rows[1..].to_vec(),
            };
            Rc::new(Tree::Guard {
                arm: r.arm,
                binds,
                salt: g.salt,
                otherwise: rest(&below),
            })
        }
    }
}
pub(crate) fn compile_tree(m: &Matrix, h: Heuristic) -> Rc<Tree> {
    let mut rec = |m: &Matrix| compile_tree(m, h);
    if m.rows.is_empty() {
        fail()
    } else if !m.rows[0].pats.iter().any(refutable) {
        finish(m, &mut rec)
    } else {
        switch(m, choose(m, h), &mut rec)
    }
}
/// The "mixture rule": group the leading rows that test the same column; everything below the group is compiled once, as the fallback.
pub(crate) fn compile_backtracking(m: &Matrix) -> Rc<Tree> {
    let mut rec = |m: &Matrix| compile_backtracking(m);
    if m.rows.is_empty() {
        return fail();
    }
    if !m.rows[0].pats.iter().any(refutable) {
        return finish(m, &mut rec);
    }
    let c = choose(m, Heuristic::FirstColumn);
    let group = m.rows.iter().take_while(|r| refutable(&r.pats[c])).count();
    let head = Matrix {
        cols: m.cols.clone(),
        rows: m.rows[..group].to_vec(),
    };
    let first = switch(&head, c, &mut rec);
    if group == m.rows.len() {
        first
    } else {
        Rc::new(Tree::Try(
            first,
            compile_backtracking(&Matrix {
                cols: m.cols.clone(),
                rows: m.rows[group..].to_vec(),
            }),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tree::tree_size;
    use crate::types::{Arm, OPT};

    fn option_arms() -> Vec<Arm> {
        // match o { None => 0, Some(_) => 1 }
        vec![
            Arm {
                pat: Pat::Ctor(0, vec![]),
                guard: None,
            },
            Arm {
                pat: Pat::Ctor(1, vec![Pat::Wild]),
                guard: None,
            },
        ]
    }

    #[test]
    fn a_complete_switch_needs_no_default() {
        let t = compile_tree(&Matrix::new(OPT, &option_arms()), Heuristic::FirstColumn);
        let Tree::Switch { cases, default, .. } = &*t else {
            panic!("a switch")
        };
        assert_eq!(cases.len(), 2);
        assert!(default.is_none());
    }

    #[test]
    fn backtracking_falls_through_to_the_rest_of_the_rows() {
        // match o { None => 0, _ => 1 }: the wildcard row is compiled once, as the fallback.
        let arms = vec![
            Arm {
                pat: Pat::Ctor(0, vec![]),
                guard: None,
            },
            Arm {
                pat: Pat::Wild,
                guard: None,
            },
        ];
        let t = compile_backtracking(&Matrix::new(OPT, &arms));
        assert!(matches!(&*t, Tree::Try(..)));
        assert_eq!(
            tree_size(&compile_tree(
                &Matrix::new(OPT, &arms),
                Heuristic::FirstColumn
            )),
            3
        );
    }
}
