//! The brute-force oracle for the join order: enumerate EVERY ordered binary join tree (n! * Catalan(n-1)), cost
//! each with the same operator choices, and take the minimum. The DP must find the same cost.

use std::collections::HashMap;

use crate::join_graph::Ctx;
use crate::join_order::{Shape, splits};
use crate::physical::PlanSet;

/// Brute force oracle: enumerate EVERY ordered binary join tree (n! * Catalan(n-1)), evaluate each with the same operator choices, take the minimum.
enum Tree {
    Leaf(usize),
    Node(Box<Tree>, Box<Tree>),
}

fn all_trees(mask: u32, memo: &mut HashMap<u32, Vec<std::rc::Rc<Tree>>>) -> Vec<std::rc::Rc<Tree>> {
    if let Some(v) = memo.get(&mask) {
        return v.clone();
    }
    let v = if mask.count_ones() == 1 {
        vec![std::rc::Rc::new(Tree::Leaf(mask.trailing_zeros() as usize))]
    } else {
        let mut v = Vec::new();
        for (s1, s2) in splits(mask, Shape::Bushy) {
            for a in all_trees(s1, memo) {
                for b in all_trees(s2, memo) {
                    v.push(std::rc::Rc::new(Tree::Node(
                        Box::new(clone_tree(&a)),
                        Box::new(clone_tree(&b)),
                    )));
                }
            }
        }
        v
    };
    memo.insert(mask, v.clone());
    v
}
fn clone_tree(t: &Tree) -> Tree {
    match t {
        Tree::Leaf(i) => Tree::Leaf(*i),
        Tree::Node(a, b) => Tree::Node(Box::new(clone_tree(a)), Box::new(clone_tree(b))),
    }
}
fn tree_mask(t: &Tree) -> u32 {
    match t {
        Tree::Leaf(i) => 1 << i,
        Tree::Node(a, b) => tree_mask(a) | tree_mask(b),
    }
}

fn eval_tree(ctx: &Ctx, t: &Tree, cross: bool) -> Option<PlanSet> {
    match t {
        Tree::Leaf(i) => Some(PlanSet::of(ctx.leaf[*i].clone())),
        Tree::Node(a, b) => {
            let (pa, pb) = (eval_tree(ctx, a, cross)?, eval_tree(ctx, b, cross)?);
            let mut acc = PlanSet::default();
            ctx.join_sets(tree_mask(a), &pa, tree_mask(b), &pb, cross, &mut acc);
            (!acc.0.is_empty()).then_some(acc)
        }
    }
}

pub(crate) fn brute_force_cost(ctx: &Ctx, cross: bool) -> Option<f64> {
    let full = (1u32 << ctx.leaf.len()) - 1;
    all_trees(full, &mut HashMap::new())
        .iter()
        .filter_map(|t| eval_tree(ctx, t, cross))
        .map(|s| s.cheapest().cost)
        .min_by(f64::total_cmp)
}
