//! Hand-written matrices: three booleans, list zip, the exponential disjoint pairs, and Okasaki's red-black balance.

use std::collections::HashSet;
use std::fmt::Write;
use std::rc::Rc;

use crate::checks::differential::compiler_names;
use crate::checks::inputs::universe;
use crate::compile::{HEURISTICS, compile_backtracking, compile_tree};
use crate::matrix::{Matrix, Row};
use crate::naive::{expand, match_simple, naive_match};
use crate::tree::{Tree, dag_size, run, tree_size};
use crate::types::{Arm, BOOL, LIST, Pat, TREE, TyId, Value, sorted};
use crate::usefulness::{missing_case, redundant_arms, show_pat};

// ---------------------------------------------------------------- classic examples

/// Compile a hand-written matrix whose columns are given directly (a tuple scrutinee).
fn tuple_matrix(tys: &[TyId], rows: &[Vec<Pat>]) -> Matrix {
    Matrix {
        cols: tys.iter().enumerate().map(|(i, t)| (vec![i], *t)).collect(),
        rows: rows
            .iter()
            .enumerate()
            .map(|(i, r)| Row {
                pats: r.clone(),
                binds: vec![],
                arm: i,
                guard: None,
            })
            .collect(),
    }
}
fn naive_tuple(rows: &[Vec<Pat>], vals: &[Value]) -> Option<usize> {
    rows.iter().position(|r| {
        r.iter()
            .zip(vals)
            .all(|(p, v)| expand(p).iter().any(|q| match_simple(q, v, &mut vec![])))
    })
}
/// Print sizes for every compiler on one matrix and check them against the definition on the given universe.
fn report(out: &mut String, title: &str, m: &Matrix, check: &dyn Fn(&Tree)) -> Vec<(usize, usize)> {
    writeln!(out, "   {title}").unwrap();
    let mut trees: Vec<Rc<Tree>> = HEURISTICS.iter().map(|&h| compile_tree(m, h)).collect();
    trees.push(compile_backtracking(m));
    trees
        .iter()
        .zip(compiler_names())
        .map(|(t, name)| {
            check(t);
            let sizes = (tree_size(t), dag_size(t, &mut HashSet::new()));
            writeln!(
                out,
                "     {name:<30} tree nodes {:>5}   DAG nodes {:>4}",
                sizes.0, sizes.1
            )
            .unwrap();
            sizes
        })
        .collect()
}
fn check_tuple<'a>(tys: &'a [TyId], rows: &'a [Vec<Pat>], depth: usize) -> impl Fn(&Tree) + 'a {
    move |tree| {
        let mut all = vec![vec![]];
        for t in tys {
            let vs = universe(*t, depth);
            all = all
                .iter()
                .flat_map(|p: &Vec<Value>| vs.iter().map(|v| [p.clone(), vec![v.clone()]].concat()))
                .collect();
        }
        for vals in all {
            let got = run(tree, &Value::C(0, vals.clone()), &mut 0).map(|o| o.0);
            assert_eq!(got, naive_tuple(rows, &vals), "{vals:?}");
        }
    }
}
/// Hand-written matrices, every compiler checked against the definition, with their tree and DAG sizes.
pub fn classic_examples() -> String {
    let mut out = String::new();
    writeln!(out, "-- classic matrices").unwrap();
    let (f, t, w) = (
        || Pat::Ctor(0, vec![]),
        || Pat::Ctor(1, vec![]),
        || Pat::Wild,
    );
    // the column choice changes the tree size. Here the necessity choice happens to be the WORSE one: heuristics are only heuristics.
    let rows = vec![
        vec![w(), f(), t()],
        vec![f(), t(), w()],
        vec![w(), w(), f()],
        vec![w(), w(), t()],
    ];
    let tys = [BOOL; 3];
    report(
        &mut out,
        "three booleans (_,F,T) (F,T,_) (_,_,F) (_,_,T)",
        &tuple_matrix(&tys, &rows),
        &check_tuple(&tys, &rows, 1),
    );
    // list zip: match (xs, ys)
    let nil = || Pat::Ctor(0, vec![]);
    let cons = |a: Pat, b: Pat| Pat::Ctor(1, vec![a, b]);
    let rows = vec![
        vec![nil(), w()],
        vec![w(), nil()],
        vec![cons(w(), w()), cons(w(), w())],
    ];
    let tys = [LIST; 2];
    report(
        &mut out,
        "zip: (Nil,_) (_,Nil) (Cons,Cons)",
        &tuple_matrix(&tys, &rows),
        &check_tuple(&tys, &rows, 3),
    );
    // disjoint pairs: arm i needs columns 2i and 2i+1. Both outcomes of testing column 2i still need all the later arms, so they are copied.
    let n = 7;
    let mut rows: Vec<Vec<Pat>> = (0..n)
        .map(|i| {
            (0..2 * n)
                .map(|j| if j / 2 == i { t() } else { w() })
                .collect()
        })
        .collect();
    rows.push(vec![w(); 2 * n]);
    let tys = vec![BOOL; 2 * n];
    let sizes = report(
        &mut out,
        "7 disjoint pairs (T,T,_..) (_,_,T,T,_..): the tree is exponential, sharing and backtracking stay linear",
        &tuple_matrix(&tys, &rows),
        &check_tuple(&tys, &rows, 1),
    );
    assert!(
        sizes[0].0 >= 1 << n,
        "the unshared first-column tree is exponential: {}",
        sizes[0].0
    );
    assert!(sizes[0].1 <= 4 * n, "the shared tree is linear: {sizes:?}");
    // per arm: Try, two switches, a leaf and the two `Fail` defaults; plus the final default leaf
    assert_eq!(
        sizes[4].0,
        6 * n + 1,
        "the backtracking automaton never copies a row"
    );
    out
}
/// Okasaki's red-black balance: four rotations written as four arms (here: only shapes and colours matter).
/// Okasaki's balance: compiled, checked on every tree up to depth 3, exhaustive, and the witness without a default.
pub fn red_black_balance() -> String {
    let mut out = String::new();
    // a local type universe does not fit `TYPES`, so use TREE with BOOL as the colour: T = red, F = black
    let node = |l: Pat, red: usize, r: Pat| Pat::Ctor(1, vec![l, Pat::Ctor(red, vec![]), r]);
    let red = |l: Pat, r: Pat| node(l, 1, r);
    let black = |l: Pat, r: Pat| node(l, 0, r);
    let w = || Pat::Wild;
    let arms: Vec<Arm> = [
        black(red(red(w(), w()), w()), w()),
        black(red(w(), red(w(), w())), w()),
        black(w(), red(red(w(), w()), w())),
        black(w(), red(w(), red(w(), w()))),
        w(),
    ]
    .into_iter()
    .map(|pat| Arm { pat, guard: None })
    .collect();
    let values = universe(TREE, 3); // the patterns look at grandchildren: paths of length 2 (and their colour)
    let m = Matrix::new(TREE, &arms);
    let check = |tree: &Tree| {
        for v in &values {
            assert_eq!(
                sorted(run(tree, v, &mut 0)),
                sorted(naive_match(&arms, v)),
                "{v:?}"
            );
        }
    };
    report(
        &mut out,
        &format!(
            "red-black balance (4 rotations + default), checked on {} trees",
            values.len()
        ),
        &m,
        &check,
    );
    assert_eq!(missing_case(TREE, &arms), None);
    assert!(redundant_arms(TREE, &arms).is_empty());
    let witness =
        missing_case(TREE, &arms[..4]).expect("without the default arm something is missing");
    writeln!(
        out,
        "     without the default arm, rustc-style error: pattern `{}` not covered",
        show_pat(TREE, &witness)
    )
    .unwrap();
    out
}
