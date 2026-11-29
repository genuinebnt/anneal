//! Heuristics for 50 to 200 relations, where exact DP is out of reach: GOO (greedy), IDP (iterative DP over at most
//! k clusters), the linearised interval DP over a greedy order, and the adaptive choice between them.

use std::collections::{HashMap, HashSet};

use crate::bottom_up::dp_ccp;
use crate::query::Query;
use crate::util::INF;

/// IDP examines at most this many connected cluster sets per level (keeps star-shaped queries tractable).
const LEVEL_BUDGET: usize = 3000;

#[derive(Clone)]
struct Cl {
    mem: Vec<usize>,
    card: f64,
    cost: f64,
}

fn single(q: &Query, i: usize) -> Cl {
    Cl {
        mem: vec![i],
        card: q.card[i],
        cost: 0.0,
    }
}

/// Selectivity product between two clusters and whether any predicate links them.
fn link(q: &Query, a: &Cl, b: &Cl) -> (bool, f64) {
    let (mut linked, mut s) = (false, 1.0);
    for &x in &a.mem {
        for &y in &b.mem {
            if q.has[x * q.n + y] {
                linked = true;
                s *= q.sel[x * q.n + y];
            }
        }
    }
    (linked, s)
}

fn join_cl(a: &Cl, b: &Cl, sel: f64) -> Cl {
    let card = a.card * b.card * sel;
    Cl {
        mem: a.mem.iter().chain(&b.mem).copied().collect(),
        card,
        cost: a.cost + b.cost + card,
    }
}

/// Greedy Operator Ordering: repeatedly merge the linked cluster pair with the smallest result cardinality.
pub(crate) fn goo(q: &Query) -> f64 {
    let mut cls: Vec<Cl> = (0..q.n).map(|i| single(q, i)).collect();
    while cls.len() > 1 {
        let mut pick: Option<(usize, usize, f64, f64)> = None;
        for i in 0..cls.len() {
            for j in i + 1..cls.len() {
                let (linked, s) = link(q, &cls[i], &cls[j]);
                let card = cls[i].card * cls[j].card * s;
                if linked && pick.is_none_or(|p| card < p.3) {
                    pick = Some((i, j, s, card));
                }
            }
        }
        let (i, j, s, _) = pick.expect("query graph must be connected");
        let b = cls.remove(j);
        let a = cls.remove(i);
        cls.push(join_cl(&a, &b, s));
    }
    cls[0].cost
}

/// Greedy linear order: start at the smallest relation, then repeatedly append the linked relation giving the smallest prefix.
/// (Neumann's version uses IKKBZ ranks; a greedy prefix works the same way for the demo and is cheaper to read.)
pub(crate) fn greedy_order(q: &Query) -> Vec<usize> {
    let start = (0..q.n)
        .min_by(|&a, &b| q.card[a].partial_cmp(&q.card[b]).unwrap())
        .unwrap();
    let mut order = vec![start];
    let mut used = vec![false; q.n];
    used[start] = true;
    let mut cur = q.card[start];
    while order.len() < q.n {
        let mut best: Option<(usize, f64)> = None;
        for v in (0..q.n).filter(|&v| !used[v] && q.adj[v].iter().any(|&u| used[u])) {
            let s: f64 = order.iter().map(|&u| q.sel[u * q.n + v]).product();
            let c = cur * q.card[v] * s;
            if best.is_none_or(|b| c < b.1) {
                best = Some((v, c));
            }
        }
        let (v, c) = best.expect("connected query");
        used[v] = true;
        order.push(v);
        cur = c;
    }
    order
}

pub(crate) fn left_deep_cost(q: &Query, order: &[usize]) -> f64 {
    let mut cl = single(q, order[0]);
    for &v in &order[1..] {
        let nxt = single(q, v);
        let (linked, s) = link(q, &cl, &nxt);
        assert!(linked, "order must keep the prefix connected");
        cl = join_cl(&cl, &nxt, s);
    }
    cl.cost
}

/// Optimal bushy tree among those whose every subtree is a contiguous interval of `order` (O(n^3) splits).
pub(crate) fn linearized_dp(q: &Query, order: &[usize]) -> f64 {
    let m = order.len();
    let mut pos = vec![0usize; q.n];
    for (i, &v) in order.iter().enumerate() {
        pos[v] = i;
    }
    let idx = |i: usize, j: usize| i * m + j;
    let mut card = vec![0.0; m * m];
    let mut cost = vec![INF; m * m];
    for i in 0..m {
        card[idx(i, i)] = q.card[order[i]];
        cost[idx(i, i)] = 0.0;
    }
    for len in 2..=m {
        for i in 0..=m - len {
            let j = i + len - 1;
            let sel: f64 = (i..j).map(|a| q.sel[order[a] * q.n + order[j]]).product();
            card[idx(i, j)] = card[idx(i, j - 1)] * card[idx(j, j)] * sel;
            let mut best = INF;
            for k in i..j {
                let (l, r) = (cost[idx(i, k)], cost[idx(k + 1, j)]);
                if !l.is_finite() || !r.is_finite() {
                    continue;
                }
                // a split is legal only if some predicate crosses it (no cross products)
                let crosses =
                    (i..=k).any(|a| q.adj[order[a]].iter().any(|&b| pos[b] > k && pos[b] <= j));
                if crosses {
                    best = best.min(l + r + card[idx(i, j)]);
                }
            }
            cost[idx(i, j)] = best;
        }
    }
    cost[idx(0, m - 1)]
}

pub(crate) fn linearized(q: &Query) -> f64 {
    linearized_dp(q, &greedy_order(q))
}

/// IDP1: exact DP over connected sets of at most k clusters, collapse the lowest-cardinality best sub-plan, repeat.
pub(crate) fn idp(q: &Query, k: usize) -> f64 {
    let mut cls: Vec<Cl> = (0..q.n).map(|i| single(q, i)).collect();
    while cls.len() > 1 {
        let m = cls.len();
        let kk = k.clamp(2, m);
        let mut owner = vec![0usize; q.n];
        for (ci, c) in cls.iter().enumerate() {
            c.mem.iter().for_each(|&v| owner[v] = ci);
        }
        let mut cadj: Vec<Vec<usize>> = vec![Vec::new(); m];
        for &(a, b, _) in &q.pairs {
            let (x, y) = (owner[a], owner[b]);
            if x != y {
                cadj[x].push(y);
                cadj[y].push(x);
            }
        }
        cadj.iter_mut().for_each(|l| {
            l.sort_unstable();
            l.dedup();
        });
        let mut best: HashMap<Vec<usize>, (f64, f64)> = HashMap::new(); // set of cluster ids -> (cost, card)
        let mut prev: Vec<Vec<usize>> = (0..m).map(|c| vec![c]).collect();
        for (c, cl) in cls.iter().enumerate() {
            best.insert(vec![c], (cl.cost, cl.card));
        }
        for _ in 2..=kk {
            let mut next: HashSet<Vec<usize>> = HashSet::new();
            for t in &prev {
                for &c in t {
                    for &v in cadj[c].iter().filter(|v| !t.contains(v)) {
                        let mut u = t.clone();
                        u.push(v);
                        u.sort_unstable();
                        next.insert(u);
                    }
                }
            }
            if next.is_empty() {
                break;
            }
            let mut level: Vec<Vec<usize>> = next.into_iter().collect();
            level.sort(); // hash order is random; sorting keeps the run deterministic
            // a hub with 199 neighbours has C(199,3) connected 4-sets; like real IDP implementations cap the work per round
            level.truncate(LEVEL_BUDGET);
            for t in &level {
                let members: Vec<usize> =
                    t.iter().flat_map(|&c| cls[c].mem.iter().copied()).collect();
                let card = q.card_of(&members);
                let mut bc = INF;
                for mask in 1..(1usize << t.len()) - 1 {
                    if mask & 1 == 0 {
                        continue; // unordered splits: the first cluster is always on the left
                    }
                    let a: Vec<usize> = (0..t.len())
                        .filter(|i| mask >> i & 1 == 1)
                        .map(|i| t[i])
                        .collect();
                    let b: Vec<usize> = (0..t.len())
                        .filter(|i| mask >> i & 1 == 0)
                        .map(|i| t[i])
                        .collect();
                    if let (Some(x), Some(y)) = (best.get(&a), best.get(&b)) {
                        bc = bc.min(x.0 + y.0 + card);
                    }
                }
                best.insert(t.clone(), (bc, card));
            }
            prev = level;
        }
        let pick = prev
            .iter()
            .min_by(|a, b| {
                let (x, y) = (best[*a], best[*b]);
                x.1.partial_cmp(&y.1)
                    .unwrap()
                    .then(x.0.partial_cmp(&y.0).unwrap())
            })
            .unwrap()
            .clone();
        assert!(pick.len() >= 2, "query graph must be connected");
        let (cost, card) = best[&pick];
        let mut mem = Vec::new();
        for &c in pick.iter().rev() {
            mem.extend(cls.remove(c).mem);
        }
        cls.push(Cl { mem, card, cost });
    }
    cls[0].cost
}

/// Neumann-style adaptive choice by estimated search space.
pub(crate) fn adaptive(q: &Query) -> (f64, &'static str) {
    if q.n <= 12 {
        let g = q.to_graph();
        (dp_ccp(&g).best(&g), "exact DPccp")
    } else if q.n <= 120 {
        // cheap candidates first, keep the best: linearised DP is O(n^3), GOO is near-free
        (linearized(q).min(goo(q)), "min(linearised DP, GOO)")
    } else {
        (idp(q, 4).min(goo(q)), "min(IDP k=4, GOO)")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::query::{Shape, gen_query};
    use crate::util::{Rng, same};

    #[test]
    fn on_a_chain_in_chain_order_the_interval_dp_is_exact() {
        // Every subtree of a cross-product-free plan of a chain is an interval of the chain.
        let mut rng = Rng::new(3);
        let q = gen_query(&mut rng, Shape::Chain, 9);
        let g = q.to_graph();
        let order: Vec<usize> = (0..9).collect();
        assert!(same(linearized_dp(&q, &order), dp_ccp(&g).best(&g)));
    }

    #[test]
    fn goo_never_beats_the_optimum_and_idp_with_k_equal_n_is_exact() {
        let mut rng = Rng::new(4);
        for shape in [Shape::Star, Shape::Cycle, Shape::Random] {
            let q = gen_query(&mut rng, shape, 7);
            let g = q.to_graph();
            let opt = dp_ccp(&g).best(&g);
            assert!(goo(&q) >= opt * (1.0 - 1e-9), "{shape:?}");
            assert!(same(idp(&q, 7), opt), "{shape:?}");
        }
    }
}
