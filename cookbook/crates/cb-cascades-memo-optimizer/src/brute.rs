//! The brute force: every ordered bushy join tree without cross products, each costed for every required order with
//! the same cost model. The memo's answer must equal the best of them.

use std::collections::HashMap;

use crate::cost;
use crate::query::{INF, NCOL, Query, Req, bits, col_id};

#[derive(Clone)]
pub(crate) enum Tree {
    Leaf(usize),
    Join(Box<Tree>, Box<Tree>),
}

/// all ordered binary join trees over `set` without cross products
fn all_trees(q: &Query, set: u32, cache: &mut HashMap<u32, Vec<Tree>>) -> Vec<Tree> {
    if let Some(v) = cache.get(&set) {
        return v.clone();
    }
    let mut out = vec![];
    if set.count_ones() == 1 {
        out.push(Tree::Leaf(set.trailing_zeros() as usize));
    } else {
        let mut l = (set - 1) & set;
        while l != 0 {
            let r = set ^ l;
            if !q.edges_between(l, r).is_empty() {
                let (ls, rs) = (all_trees(q, l, cache), all_trees(q, r, cache));
                for a in &ls {
                    for b in &rs {
                        out.push(Tree::Join(Box::new(a.clone()), Box::new(b.clone())));
                    }
                }
            }
            l = (l - 1) & set;
        }
    }
    cache.insert(set, out.clone());
    out
}

/// best cost of one fixed tree for every possible required order (None, or any column of its tables)
pub(crate) struct Profile {
    tables: u32,
    by_req: HashMap<Req, f64>,
}

fn finish(q: &Query, tables: u32, rows: f64, opts: Vec<(f64, Vec<usize>)>) -> Profile {
    let mut by_req = HashMap::new();
    by_req.insert(None, opts.iter().map(|o| o.0).fold(INF, f64::min));
    for t in bits(tables) {
        for c in 0..NCOL {
            let col = col_id(t, c);
            let best = opts
                .iter()
                .map(|(cost, d)| {
                    cost + if d.contains(&col) {
                        0.0
                    } else {
                        cost::sort(rows)
                    }
                })
                .fold(INF, f64::min);
            by_req.insert(Some(col), best);
        }
    }
    let _ = q;
    Profile { tables, by_req }
}

fn profile(q: &Query, t: &Tree) -> Profile {
    match t {
        Tree::Leaf(x) => {
            let fm = q.filters_of(1 << x); // filters are applied at the leaves (pushing them down is never worse in this model)
            let rows = q.card(1 << x, fm);
            let opts = vec![
                (cost::seq_scan(q, *x), vec![]),
                (cost::index_scan(q, *x, fm), vec![col_id(*x, 0)]),
            ];
            finish(q, 1 << x, rows, opts)
        }
        Tree::Join(l, r) => {
            let (pl, pr) = (profile(q, l), profile(q, r));
            let tables = pl.tables | pr.tables;
            let (cl, cr) = (
                q.card(pl.tables, q.filters_of(pl.tables)),
                q.card(pr.tables, q.filters_of(pr.tables)),
            );
            let co = q.card(tables, q.filters_of(tables));
            let (nl, nr) = (pl.by_req[&None], pr.by_req[&None]);
            let mut opts = vec![
                (nl + nr + cost::hash_join(cl, cr, co), vec![]),
                (nl + nr + cost::nested_loop(cl, cr, co), vec![]),
            ];
            for (lc, rc) in q.edges_between(pl.tables, pr.tables) {
                opts.push((
                    pl.by_req[&Some(lc)] + pr.by_req[&Some(rc)] + cost::merge_join(cl, cr, co),
                    vec![lc, rc],
                ));
            }
            finish(q, tables, co, opts)
        }
    }
}

/// (optimal cost for the query's order, number of join trees examined)
pub(crate) fn brute_force(q: &Query) -> (f64, usize) {
    let trees = all_trees(q, q.all(), &mut HashMap::new());
    let best = trees
        .iter()
        .map(|t| profile(q, t).by_req[&q.order])
        .fold(INF, f64::min);
    (best, trees.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_three_chain_has_eight_ordered_trees_and_never_a_cross_product() {
        // 2^(n-1) * Catalan(n-1) = 4 * 2
        let (_, trees) = brute_force(&Query::shaped(3, false, 100.0));
        assert_eq!(trees, 8);
        let (_, clique) = brute_force(&Query::shaped(3, true, 100.0));
        assert_eq!(clique, 12, "(2n-2)!/(n-1)! for a clique");
    }
}
