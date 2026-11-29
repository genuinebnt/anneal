//! The tables the queries run on: a TPC-H flavoured lineitem, orders and customer, stored column by column, and the
//! seeded generator that fills them. With `skew`, the first 1% of orders own about 300 lineitems each.

pub(crate) struct Rng(pub(crate) u64);
impl Rng {
    pub(crate) fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    pub(crate) fn below(&mut self, n: u64) -> u64 {
        self.next() % n.max(1)
    }
}

// ---------------------------------------------------------------- tables
/// Columnar lineitem: parallel scans read only the columns a pipeline needs.
pub(crate) struct Lineitem {
    pub(crate) orderkey: Vec<u32>,
    pub(crate) price: Vec<u64>,
    pub(crate) disc: Vec<u64>,
    pub(crate) flag: Vec<u8>,
    pub(crate) status: Vec<u8>,
    pub(crate) shipdate: Vec<u32>,
}
pub(crate) struct Orders {
    pub(crate) cust: Vec<u32>,
    pub(crate) date: Vec<u32>,
} // orderkey = row index
pub(crate) struct Customer {
    pub(crate) seg: Vec<u8>,
} // custkey = row index
pub(crate) struct Db {
    pub(crate) li: Lineitem,
    pub(crate) ord: Orders,
    pub(crate) cust: Customer,
}

/// `skew`: the first 1% of orders own ~300 lineitems each, so their morsels (and group sizes) are much heavier.
pub(crate) fn gen_db(rng: &mut Rng, n_orders: usize, skew: bool) -> Db {
    let n_cust = (n_orders / 8).max(4);
    let cust = Customer {
        seg: (0..n_cust).map(|_| rng.below(5) as u8).collect(),
    };
    let mut ord = Orders {
        cust: vec![],
        date: vec![],
    };
    let mut li = Lineitem {
        orderkey: vec![],
        price: vec![],
        disc: vec![],
        flag: vec![],
        status: vec![],
        shipdate: vec![],
    };
    for o in 0..n_orders {
        ord.cust.push(rng.below(n_cust as u64) as u32);
        let d = rng.below(2400) as u32;
        ord.date.push(d);
        let lines = if skew && o < n_orders / 100 {
            300
        } else {
            1 + rng.below(7)
        };
        for _ in 0..lines {
            li.orderkey.push(o as u32);
            li.price.push(100 + rng.below(100_000));
            li.disc.push(rng.below(11));
            li.flag.push(rng.below(3) as u8);
            li.status.push(rng.below(2) as u8);
            li.shipdate.push(d + 1 + rng.below(120) as u32);
        }
    }
    Db { li, ord, cust }
}
