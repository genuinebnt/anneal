//! The data the demo and the checks plan over: tables built from rows (statistics and indexes included), the
//! four-table shop, and random small databases for the differential tests.

use std::collections::HashMap;

use crate::catalog::{Catalog, ColStats, TableMeta};
use crate::util::{NULL, Rng, Row, Zipf};

/// A database: the catalog, the rows of every table and the indexes.
pub struct Db {
    pub(crate) cat: Catalog,
    pub(crate) data: Vec<Vec<Row>>,
    /// Sorted (key, row id) pairs per indexed column: a stand-in for a B-tree. NULLs are not indexed.
    pub(crate) index: HashMap<(usize, usize), Vec<(i64, usize)>>,
}

impl Db {
    /// The catalog: what [`optimize`](crate::optimize) and [`explained`](crate::explained) plan with.
    pub fn catalog(&self) -> &Catalog {
        &self.cat
    }
}

/// One table to build: made by [`spec`], turned into a database by [`make_db`].
pub struct TableSpec {
    name: String,
    cols: Vec<String>,
    indexed: Vec<usize>,
    rows: Vec<Row>,
}

/// A table called `name` with these columns, an index on each column number in `indexed`, and these rows.
pub fn spec(name: &str, cols: &[&str], indexed: &[usize], rows: Vec<Row>) -> TableSpec {
    TableSpec {
        name: name.into(),
        cols: cols.iter().map(|s| s.to_string()).collect(),
        indexed: indexed.to_vec(),
        rows,
    }
}

/// Builds the tables (table ids in order, from 0), ANALYZEs every column and builds the indexes.
pub fn make_db(specs: Vec<TableSpec>) -> Db {
    let (mut tables, mut data, mut index) = (Vec::new(), Vec::new(), HashMap::new());
    for (t, s) in specs.into_iter().enumerate() {
        let stats = (0..s.cols.len())
            .map(|c| ColStats::analyze(&s.rows, c))
            .collect();
        for &c in &s.indexed {
            let mut ix: Vec<(i64, usize)> = s
                .rows
                .iter()
                .enumerate()
                .filter(|(_, r)| r[c] != NULL)
                .map(|(i, r)| (r[c], i))
                .collect();
            ix.sort_unstable();
            index.insert((t, c), ix);
        }
        tables.push(TableMeta {
            name: s.name,
            cols: s.cols,
            rows: s.rows.len(),
            stats,
            indexed: s.indexed,
        });
        data.push(s.rows);
    }
    Db {
        cat: Catalog {
            tables,
            use_mcv: true,
        },
        data,
        index,
    }
}

/// The demo schema. users.country/users.city are CORRELATED (city = country*5 + 0..4), users.tier is ZIPF-skewed,
/// users.age has 5% NULLs; orders columns are independent uniform.
pub(crate) fn shop_db(rng: &mut Rng) -> Db {
    let zipf = Zipf::new(50, 1.3);
    let users = (0..5000i64)
        .map(|i| {
            let country = rng.range(0, 39);
            vec![
                i,
                if rng.chance(0.05) {
                    NULL
                } else {
                    rng.range(18, 80)
                },
                country,
                country * 5 + rng.range(0, 4),
                zipf.sample(rng),
            ]
        })
        .collect();
    let orders = (0..20000i64)
        .map(|i| vec![i, rng.range(0, 4999), rng.range(0, 499), rng.range(1, 1000)])
        .collect();
    let products = (0..500i64)
        .map(|i| vec![i, rng.range(0, 19), rng.range(1, 200)])
        .collect();
    let shipments = (0..12000i64)
        .map(|i| vec![i, rng.range(0, 19999), rng.range(0, 14)])
        .collect();
    make_db(vec![
        spec(
            "users",
            &["id", "age", "country", "city", "tier"],
            &[0, 2],
            users,
        ),
        spec(
            "orders",
            &["id", "user_id", "product_id", "amount"],
            &[0, 1, 3],
            orders,
        ),
        spec("products", &["id", "category", "price"], &[0], products),
        spec("shipments", &["id", "order_id", "days"], &[1], shipments),
    ])
}

/// Small random database for differential testing: c0 ~ join key (small domain), c1 in 0..8, c2 in 0..50 with 8% NULLs.
pub(crate) fn rand_db(rng: &mut Rng, nt: usize, max_rows: i64) -> Db {
    let specs = (0..nt)
        .map(|t| {
            let n = rng.range(max_rows / 2, max_rows);
            let k = (n / 2).max(2);
            let rows = (0..n)
                .map(|_| {
                    vec![
                        rng.range(0, k - 1),
                        rng.range(0, 7),
                        if rng.chance(0.08) {
                            NULL
                        } else {
                            rng.range(0, 49)
                        },
                    ]
                })
                .collect();
            let indexed: Vec<usize> = (0..3).filter(|_| rng.chance(0.4)).collect();
            spec(&format!("t{t}"), &["c0", "c1", "c2"], &indexed, rows)
        })
        .collect();
    make_db(specs)
}
