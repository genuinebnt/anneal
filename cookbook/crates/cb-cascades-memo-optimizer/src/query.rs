//! The query and its statistics: tables with row counts and value domains, equi-join edges and range filters with
//! their selectivities, an optional ORDER BY, and the cardinality estimate every group's logical property uses.

pub(crate) const NCOL: usize = 3; // columns per table: c0 (indexed), c1, c2
pub(crate) const MAXT: usize = 6; // tables an EXECUTED query may have (rows are fixed-size arrays)
pub(crate) const INF: f64 = f64::INFINITY;

pub(crate) type Row = [i64; MAXT * NCOL]; // column id = table * NCOL + col; cells of absent tables stay 0
pub(crate) type GroupId = usize;
pub(crate) type Req = Option<usize>; // required sort order: a column id, or no requirement

pub(crate) fn col_id(t: usize, c: usize) -> usize {
    t * NCOL + c
}
pub(crate) fn bits(mask: u32) -> impl Iterator<Item = usize> {
    (0..32).filter(move |i| mask >> i & 1 == 1)
}
pub(crate) fn close(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-6 * a.abs().max(b.abs()).max(1.0)
}

/// equi-join predicate t_a.c_ca = t_b.c_cb with its estimated selectivity 1/max(ndv)
#[derive(Clone, Debug)]
struct Edge {
    a: usize,
    ca: usize,
    b: usize,
    cb: usize,
    sel: f64,
}
/// range filter lo <= t.col <= hi
#[derive(Clone, Debug)]
pub(crate) struct Filter {
    pub(crate) t: usize,
    pub(crate) col: usize,
    pub(crate) lo: i64,
    pub(crate) hi: i64,
    pub(crate) sel: f64,
}
#[derive(Clone, Debug)]
pub(crate) struct Query {
    pub(crate) n: usize,
    pub(crate) nrows: Vec<f64>,
    pub(crate) dom: Vec<[i64; NCOL]>, // values of t.c lie in 0..dom (uniform): the "statistics"
    edges: Vec<Edge>,
    pub(crate) filters: Vec<Filter>,
    pub(crate) order: Req,
}

impl Query {
    pub(crate) fn new(
        nrows: Vec<f64>,
        dom: Vec<[i64; NCOL]>,
        edges: &[(usize, usize, usize, usize)],
        filters: &[(usize, usize, i64, i64)],
        order: Req,
    ) -> Query {
        let edges = edges
            .iter()
            .map(|&(a, ca, b, cb)| Edge {
                a,
                ca,
                b,
                cb,
                sel: 1.0 / dom[a][ca].max(dom[b][cb]) as f64,
            })
            .collect();
        let filters = filters
            .iter()
            .map(|&(t, col, lo, hi)| Filter {
                t,
                col,
                lo,
                hi,
                sel: ((hi - lo + 1) as f64 / dom[t][col] as f64).min(1.0),
            })
            .collect();
        Query {
            n: nrows.len(),
            nrows,
            dom,
            edges,
            filters,
            order,
        }
    }
    /// clique on column 0 / chain on column 0, no filters: the shapes with closed-form group counts
    pub(crate) fn shaped(n: usize, clique: bool, rows: f64) -> Query {
        let mut e = vec![];
        for a in 0..n {
            for b in a + 1..n {
                if clique || b == a + 1 {
                    e.push((a, 0, b, 0));
                }
            }
        }
        Query::new(vec![rows; n], vec![[100; NCOL]; n], &e, &[], None)
    }
    pub(crate) fn all(&self) -> u32 {
        (1u32 << self.n) - 1
    }
    /// the filters that mention only tables of `tables` (what a group over those tables may have applied)
    pub(crate) fn filters_of(&self, tables: u32) -> u32 {
        (0..self.filters.len())
            .filter(|&i| tables >> self.filters[i].t & 1 == 1)
            .fold(0, |m, i| m | 1 << i)
    }
    /// LOGICAL PROPERTY: cardinality of the relation over `tables` with filters `fm` applied (independence assumption, floor 1)
    pub(crate) fn card(&self, tables: u32, fm: u32) -> f64 {
        let mut c: f64 = bits(tables).map(|t| self.nrows[t]).product();
        c *= bits(fm).map(|i| self.filters[i].sel).product::<f64>();
        for e in &self.edges {
            if tables >> e.a & 1 == 1 && tables >> e.b & 1 == 1 {
                c *= e.sel;
            }
        }
        c.max(1.0)
    }
    /// predicates linking `l` to `r`, as (column id in l, column id in r)
    pub(crate) fn edges_between(&self, l: u32, r: u32) -> Vec<(usize, usize)> {
        let mut out = vec![];
        for e in &self.edges {
            if l >> e.a & 1 == 1 && r >> e.b & 1 == 1 {
                out.push((col_id(e.a, e.ca), col_id(e.b, e.cb)));
            } else if l >> e.b & 1 == 1 && r >> e.a & 1 == 1 {
                out.push((col_id(e.b, e.cb), col_id(e.a, e.ca)));
            }
        }
        out
    }
    // No check needs it at run time (random queries are connected by construction); the unit tests use it.
    #[allow(dead_code)]
    fn is_connected(&self, set: u32) -> bool {
        let Some(first) = bits(set).next() else {
            return true;
        };
        let mut seen = 1u32 << first;
        loop {
            let before = seen;
            for e in &self.edges {
                let (a, b) = (1u32 << e.a, 1u32 << e.b);
                if set & a != 0 && set & b != 0 && (seen & (a | b) != 0) {
                    seen |= a | b;
                }
            }
            if seen == before {
                return seen == set;
            }
        }
    }
    /// a left-deep join order in which every prefix is connected (BFS over the join graph)
    pub(crate) fn connected_order(&self) -> Vec<usize> {
        let mut order = vec![0usize];
        let mut seen = 1u32;
        while order.len() < self.n {
            let next = (0..self.n)
                .find(|&t| seen >> t & 1 == 0 && !self.edges_between(seen, 1 << t).is_empty())
                .expect("query graph must be connected");
            seen |= 1 << next;
            order.push(next);
        }
        order
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_chain_is_connected_only_through_its_middle() {
        let q = Query::shaped(3, false, 100.0);
        assert!(q.is_connected(0b111) && q.is_connected(0b011));
        assert!(!q.is_connected(0b101), "t0 and t2 share no edge");
        assert!(q.edges_between(0b001, 0b100).is_empty());
        assert_eq!(
            q.edges_between(0b010, 0b001),
            [(col_id(1, 0), col_id(0, 0))],
            "columns come out in l, r order"
        );
    }

    #[test]
    fn a_filter_shrinks_the_estimate_by_its_selectivity() {
        let q = Query::new(
            vec![1000.0],
            vec![[100, 10, 10]],
            &[],
            &[(0, 0, 0, 24)],
            None,
        );
        assert!(close(q.card(1, 0), 1000.0));
        assert!(close(q.card(1, q.filters_of(1)), 250.0));
        assert_eq!(q.connected_order(), [0]);
    }
}
