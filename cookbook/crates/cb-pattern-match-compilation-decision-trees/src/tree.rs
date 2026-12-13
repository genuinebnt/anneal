//! The compiled form: a decision tree (switches, guards, leaves, and `Try` for backtracking), how to run it, its size,
//! hash-consing into a DAG, and the "never tests a place twice" property.

use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use crate::matrix::Occ;
use crate::types::{Bindings, Guard, Outcome, Value};

// ---------------------------------------------------------------- the compiled form

#[derive(Debug, PartialEq, Eq, Hash)]
pub(crate) enum Tree {
    Fail,
    Leaf {
        arm: usize,
        binds: Vec<(usize, Occ)>,
    },
    Guard {
        arm: usize,
        binds: Vec<(usize, Occ)>,
        salt: u64,
        otherwise: Rc<Tree>,
    },
    Switch {
        occ: Occ,
        cases: Vec<(usize, Rc<Tree>)>,
        default: Option<Rc<Tree>>,
    },
    IntSwitch {
        occ: Occ,
        cases: Vec<((i64, i64), Rc<Tree>)>,
        default: Option<Rc<Tree>>,
    },
    /// backtracking: run the first; if it reaches `Fail`, run the second
    Try(Rc<Tree>, Rc<Tree>),
}
fn lookup<'v>(v: &'v Value, occ: &[usize]) -> &'v Value {
    occ.iter().fold(v, |v, i| match v {
        Value::C(_, args) => &args[*i],
        Value::I(_) => panic!("occurrence goes below an integer"),
    })
}
/// Run a tree; `tests` counts switch and guard nodes executed.
pub(crate) fn run(t: &Tree, v: &Value, tests: &mut usize) -> Outcome {
    let bind = |binds: &[(usize, Occ)]| -> Bindings {
        binds
            .iter()
            .map(|(x, o)| (*x, lookup(v, o).clone()))
            .collect()
    };
    match t {
        Tree::Fail => None,
        Tree::Leaf { arm, binds } => Some((*arm, bind(binds))),
        Tree::Guard {
            arm,
            binds,
            salt,
            otherwise,
        } => {
            *tests += 1;
            let b = bind(binds);
            if (Guard { salt: *salt }).holds(&b) {
                Some((*arm, b))
            } else {
                run(otherwise, v, tests)
            }
        }
        Tree::Switch {
            occ,
            cases,
            default,
        } => {
            *tests += 1;
            let Value::C(k, _) = lookup(v, occ) else {
                panic!("switch on a non-constructor")
            };
            match cases.iter().find(|(c, _)| c == k) {
                Some((_, sub)) => run(sub, v, tests),
                None => default.as_ref().and_then(|d| run(d, v, tests)),
            }
        }
        Tree::IntSwitch {
            occ,
            cases,
            default,
        } => {
            *tests += 1;
            let Value::I(k) = lookup(v, occ) else {
                panic!("integer switch on a constructor")
            };
            match cases.iter().find(|((a, b), _)| a <= k && k <= b) {
                Some((_, sub)) => run(sub, v, tests),
                None => default.as_ref().and_then(|d| run(d, v, tests)),
            }
        }
        Tree::Try(a, b) => run(a, v, tests).or_else(|| run(b, v, tests)),
    }
}
fn children(t: &Tree) -> Vec<&Rc<Tree>> {
    match t {
        Tree::Fail | Tree::Leaf { .. } => vec![],
        Tree::Guard { otherwise, .. } => vec![otherwise],
        Tree::Switch { cases, default, .. } => cases.iter().map(|c| &c.1).chain(default).collect(),
        Tree::IntSwitch { cases, default, .. } => {
            cases.iter().map(|c| &c.1).chain(default).collect()
        }
        Tree::Try(a, b) => vec![a, b],
    }
}
pub(crate) fn tree_size(t: &Tree) -> usize {
    1 + children(t).iter().map(|c| tree_size(c)).sum::<usize>()
}
/// Number of distinct subtrees = number of nodes after sharing. `Rc<Tree>` hashes and compares by VALUE, so equal subtrees collapse.
pub(crate) fn dag_size<'t>(t: &'t Tree, seen: &mut HashSet<&'t Tree>) -> usize {
    if seen.insert(t) {
        for c in children(t) {
            dag_size(c, seen);
        }
    }
    seen.len()
}
/// Hash-cons: rebuild the tree so that equal subtrees are the same allocation.
pub(crate) fn share(t: &Rc<Tree>, pool: &mut HashMap<Rc<Tree>, Rc<Tree>>) -> Rc<Tree> {
    if let Some(s) = pool.get(t) {
        return s.clone();
    }
    let mut go = |c: &Rc<Tree>| share(c, pool);
    let rebuilt = Rc::new(match &**t {
        Tree::Fail => Tree::Fail,
        Tree::Leaf { arm, binds } => Tree::Leaf {
            arm: *arm,
            binds: binds.clone(),
        },
        Tree::Guard {
            arm,
            binds,
            salt,
            otherwise,
        } => Tree::Guard {
            arm: *arm,
            binds: binds.clone(),
            salt: *salt,
            otherwise: go(otherwise),
        },
        Tree::Switch {
            occ,
            cases,
            default,
        } => Tree::Switch {
            occ: occ.clone(),
            cases: cases.iter().map(|(k, c)| (*k, go(c))).collect(),
            default: default.as_ref().map(&mut go),
        },
        Tree::IntSwitch {
            occ,
            cases,
            default,
        } => Tree::IntSwitch {
            occ: occ.clone(),
            cases: cases.iter().map(|(k, c)| (*k, go(c))).collect(),
            default: default.as_ref().map(&mut go),
        },
        Tree::Try(a, b) => Tree::Try(go(a), go(b)),
    });
    pool.insert(rebuilt.clone(), rebuilt.clone());
    rebuilt
}
/// On every root-to-leaf path of a decision tree, no occurrence is switched on twice.
pub(crate) fn never_retests(t: &Tree, tested: &mut Vec<Occ>) -> bool {
    match t {
        Tree::Switch { occ, .. } | Tree::IntSwitch { occ, .. } => {
            if tested.contains(occ) {
                return false;
            }
            tested.push(occ.clone());
            let ok = children(t).iter().all(|c| never_retests(c, tested));
            tested.pop();
            ok
        }
        _ => children(t).iter().all(|c| never_retests(c, tested)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn leaf(arm: usize) -> Rc<Tree> {
        Rc::new(Tree::Leaf { arm, binds: vec![] })
    }

    #[test]
    fn sharing_collapses_equal_subtrees() {
        let sub = || {
            Rc::new(Tree::Switch {
                occ: vec![1],
                cases: vec![(0, leaf(0)), (1, leaf(1))],
                default: None,
            })
        };
        let t = Rc::new(Tree::Switch {
            occ: vec![0],
            cases: vec![(0, sub()), (1, sub())],
            default: None,
        });
        assert_eq!(tree_size(&t), 7);
        assert_eq!(dag_size(&t, &mut HashSet::new()), 4);
        let shared = share(&t, &mut HashMap::new());
        let Tree::Switch { cases, .. } = &*shared else {
            panic!("a switch")
        };
        assert!(Rc::ptr_eq(&cases[0].1, &cases[1].1));
    }

    #[test]
    fn running_a_tree_counts_its_tests() {
        let t = Tree::Switch {
            occ: vec![],
            cases: vec![(1, leaf(7))],
            default: Some(leaf(8)),
        };
        let mut tests = 0;
        assert_eq!(run(&t, &Value::C(1, vec![]), &mut tests), Some((7, vec![])));
        assert_eq!(run(&t, &Value::C(0, vec![]), &mut tests), Some((8, vec![])));
        assert_eq!(tests, 2);
    }

    #[test]
    fn a_path_that_switches_on_a_place_twice_is_caught() {
        let inner = Rc::new(Tree::Switch {
            occ: vec![],
            cases: vec![(0, leaf(0))],
            default: None,
        });
        let t = Tree::Switch {
            occ: vec![],
            cases: vec![(0, inner)],
            default: None,
        };
        assert!(!never_retests(&t, &mut vec![]));
    }
}
