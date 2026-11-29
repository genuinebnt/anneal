//! Plan choice. Every left-deep join order whose prefixes are all connected (no cross products), each costed with
//! C_out, the sum of the intermediate result sizes an estimator predicts.

use std::collections::HashMap;

use crate::query::Query;
use crate::schema::{EDGES, NT, neighbours};

pub(crate) type EstFn<'a> = Box<dyn FnMut(&Query) -> f64 + 'a>;

pub(crate) fn all_cards(est: &mut EstFn, q: &Query) -> HashMap<u32, f64> {
    let mut m = HashMap::new();
    let full = q.mask;
    let mut sub = full;
    while sub > 0 {
        if sub.count_ones() >= 2 && connected(sub) {
            m.insert(sub, est(&q.restrict(sub)));
        }
        sub = (sub - 1) & full;
    }
    m
}

fn connected(mask: u32) -> bool {
    let first = mask.trailing_zeros();
    let (mut seen, mut grew) = (1u32 << first, true);
    while grew {
        grew = false;
        for t in 0..NT {
            if mask >> t & 1 == 1
                && seen >> t & 1 == 0
                && EDGES.iter().any(|&(c, _, p, _)| {
                    (c == t && seen >> p & 1 == 1) || (p == t && seen >> c & 1 == 1)
                })
            {
                seen |= 1 << t;
                grew = true;
            }
        }
    }
    seen == mask
}

/// All left-deep orders where every prefix is a connected join (no cross products).
pub(crate) fn orders(mask: u32) -> Vec<Vec<usize>> {
    fn go(mask: u32, cur: &mut Vec<usize>, set: u32, out: &mut Vec<Vec<usize>>) {
        if set == mask {
            out.push(cur.clone());
            return;
        }
        for t in 0..NT {
            if mask >> t & 1 == 1 && set >> t & 1 == 0 && (set == 0 || neighbours(set).contains(&t))
            {
                cur.push(t);
                go(mask, cur, set | 1 << t, out);
                cur.pop();
            }
        }
    }
    let mut out = vec![];
    go(mask, &mut vec![], 0, &mut out);
    out
}

pub(crate) fn order_cost(order: &[usize], cards: &HashMap<u32, f64>) -> f64 {
    let mut set = 1u32 << order[0];
    order[1..]
        .iter()
        .map(|&t| {
            set |= 1 << t;
            cards[&set]
        })
        .sum()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::schema::{CAST, COMPANY, MCOMP, PERSON, TITLE};

    #[test]
    fn only_orders_without_cross_products() {
        // person - cast - title is a chain: person first must be followed by cast, never by title.
        let chain = 1 << PERSON | 1 << CAST | 1 << TITLE;
        let ords = orders(chain);
        assert_eq!(ords.len(), 4, "{ords:?}");
        assert!(ords.iter().all(|o| o[1] == CAST || o[0] == CAST));
    }

    #[test]
    fn connected_follows_the_join_edges() {
        assert!(connected(1 << TITLE | 1 << MCOMP | 1 << COMPANY));
        assert!(!connected(1 << PERSON | 1 << COMPANY));
    }

    #[test]
    fn c_out_sums_the_intermediate_sizes() {
        let cards = HashMap::from([
            (1 << PERSON | 1 << CAST, 10.0),
            (1 << PERSON | 1 << CAST | 1 << TITLE, 7.0),
        ]);
        assert_eq!(order_cost(&[PERSON, CAST, TITLE], &cards), 17.0);
    }
}
