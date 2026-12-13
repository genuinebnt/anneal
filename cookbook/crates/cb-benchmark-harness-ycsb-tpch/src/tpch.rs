//! A TPC-H-like generator and three of its queries (Q1, Q3, Q6) over column vectors.
//!
//! Money is integer cents, discount and tax are integer percent, dates are days since 1992-01-01, and every sum is an exact integer.
//! The generator follows the shape of the specification (table ratios, the date rules, how return and line status derive from the
//! dates), written from memory of it and not checked against dbgen, so the selectivities are close to the real ones and not equal.

use crate::ycsb::Rng;
use std::collections::HashMap;

/// Days from 1992-01-01 to the given date.
pub fn date(y: i32, m: u32, d: u32) -> i32 {
    fn days(y: i32, m: u32, d: u32) -> i32 {
        // days from a civil date to 1970-01-01 (Howard Hinnant's algorithm)
        let y = if m <= 2 { y - 1 } else { y };
        let era = y.div_euclid(400);
        let yoe = y - era * 400;
        let mp = (m as i32 + 9) % 12;
        let doy = (153 * mp + 2) / 5 + d as i32 - 1;
        let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
        era * 146097 + doe - 719468
    }
    days(y, m, d) - days(1992, 1, 1)
}

pub const SEGMENTS: [&str; 5] = ["AUTOMOBILE", "BUILDING", "FURNITURE", "HOUSEHOLD", "MACHINERY"];

#[derive(Default)]
pub struct Customer {
    pub segment: Vec<u8>, // index into SEGMENTS; custkey = position + 1
}

#[derive(Default)]
pub struct Orders {
    pub custkey: Vec<u32>,
    pub orderdate: Vec<i32>,
    pub shippriority: Vec<u8>, // orderkey = position + 1
}

#[derive(Default)]
pub struct Lineitem {
    pub orderkey: Vec<u32>,
    pub quantity: Vec<u8>,
    pub price: Vec<i64>, // extended price in cents
    pub discount: Vec<u8>, // percent, 0 to 10
    pub tax: Vec<u8>,      // percent, 0 to 8
    pub returnflag: Vec<u8>, // b'A', b'N' or b'R'
    pub linestatus: Vec<u8>, // b'F' or b'O'
    pub shipdate: Vec<i32>,
}

pub struct Tpch {
    pub customer: Customer,
    pub orders: Orders,
    pub lineitem: Lineitem,
}

/// Scale factor 1 is 150,000 customers, 1,500,000 orders and about 6,000,000 line items.
pub fn generate(sf: f64, seed: u64) -> Tpch {
    let mut r = Rng(seed | 1);
    let (nc, no) = (((150_000.0 * sf) as u64).max(10), ((1_500_000.0 * sf) as u64).max(10));
    let mut t = Tpch { customer: Customer::default(), orders: Orders::default(), lineitem: Lineitem::default() };
    for _ in 0..nc {
        t.customer.segment.push(r.below(5) as u8);
    }
    let (first, last) = (date(1992, 1, 1), date(1998, 8, 2));
    let cutoff = date(1995, 6, 17); // "current date": what has shipped and what has been received
    for ok in 0..no as u32 {
        let orderdate = first + r.below((last - first + 1) as u64) as i32;
        t.orders.custkey.push(1 + r.below(nc) as u32);
        t.orders.orderdate.push(orderdate);
        t.orders.shippriority.push(0);
        for _ in 0..1 + r.below(7) {
            let qty = 1 + r.below(50) as u8;
            let unit = 90_000 + r.below(110_000) as i64; // part retail price, cents
            let ship = orderdate + 1 + r.below(121) as i32;
            let receipt = ship + 1 + r.below(30) as i32;
            let l = &mut t.lineitem;
            l.orderkey.push(ok + 1);
            l.quantity.push(qty);
            l.price.push(qty as i64 * unit);
            l.discount.push(r.below(11) as u8);
            l.tax.push(r.below(9) as u8);
            l.returnflag.push(if receipt <= cutoff { if r.below(2) == 0 { b'R' } else { b'A' } } else { b'N' });
            l.linestatus.push(if ship <= cutoff { b'F' } else { b'O' });
            l.shipdate.push(ship);
        }
    }
    t
}

/// One group of Q1. Prices are cents, discount and tax percent, so `sum_disc_price` is in cent-percent units of 100ths.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Q1Row {
    pub returnflag: u8,
    pub linestatus: u8,
    pub sum_qty: u64,
    pub sum_base_price: i128,
    /// sum(price * (100 - discount)): the revenue in cents times 100.
    pub sum_disc_price: i128,
    /// sum(price * (100 - discount) * (100 + tax)): in cents times 10,000.
    pub sum_charge: i128,
    pub sum_disc: u64,
    pub count: u64,
}

impl Q1Row {
    pub fn avg_qty(&self) -> f64 {
        self.sum_qty as f64 / self.count as f64
    }
    pub fn avg_price_dollars(&self) -> f64 {
        self.sum_base_price as f64 / self.count as f64 / 100.0
    }
    pub fn avg_disc(&self) -> f64 {
        self.sum_disc as f64 / self.count as f64 / 100.0
    }
}

/// Q1, the pricing summary: scan almost the whole of lineitem and aggregate into four groups.
/// `where l_shipdate <= date '1998-12-01' - 90 days group by l_returnflag, l_linestatus order by both`.
pub fn q1(t: &Tpch) -> Vec<Q1Row> {
    let l = &t.lineitem;
    let limit = date(1998, 12, 1) - 90;
    // Six possible (flag, status) pairs: a direct array index replaces a hash table.
    let mut acc: [Option<Q1Row>; 6] = Default::default();
    for i in 0..l.shipdate.len() {
        if l.shipdate[i] > limit {
            continue;
        }
        let slot = (l.returnflag[i] - b'A') as usize % 3 * 2 + (l.linestatus[i] == b'O') as usize;
        let a = acc[slot].get_or_insert(Q1Row { returnflag: l.returnflag[i], linestatus: l.linestatus[i], sum_qty: 0, sum_base_price: 0, sum_disc_price: 0, sum_charge: 0, sum_disc: 0, count: 0 });
        let disc_price = l.price[i] as i128 * (100 - l.discount[i] as i128);
        a.sum_qty += l.quantity[i] as u64;
        a.sum_base_price += l.price[i] as i128;
        a.sum_disc_price += disc_price;
        a.sum_charge += disc_price * (100 + l.tax[i] as i128);
        a.sum_disc += l.discount[i] as u64;
        a.count += 1;
    }
    let mut rows: Vec<Q1Row> = acc.into_iter().flatten().collect();
    rows.sort_by_key(|r| (r.returnflag, r.linestatus));
    rows
}

/// Q6, the forecasting revenue change: a highly selective filter and one sum, `sum(price * discount)` in cents times 100.
/// `where l_shipdate >= '1994-01-01' and l_shipdate < '1995-01-01' and l_discount between 0.05 and 0.07 and l_quantity < 24`.
pub fn q6(t: &Tpch) -> i128 {
    let l = &t.lineitem;
    let (lo, hi) = (date(1994, 1, 1), date(1995, 1, 1));
    let mut sum = 0i128;
    for i in 0..l.shipdate.len() {
        if l.shipdate[i] >= lo && l.shipdate[i] < hi && (5..=7).contains(&l.discount[i]) && l.quantity[i] < 24 {
            sum += l.price[i] as i128 * l.discount[i] as i128;
        }
    }
    sum
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Q3Row {
    pub orderkey: u32,
    /// sum(price * (100 - discount)), cents times 100.
    pub revenue: i128,
    pub orderdate: i32,
    pub shippriority: u8,
}

/// Q3, shipping priority: customer, orders and lineitem joined, the ten unshipped orders of highest value.
/// `c_mktsegment = 'BUILDING' and o_orderdate < '1995-03-15' and l_shipdate > '1995-03-15'`, ordered by revenue descending, then
/// order date ascending (then order key, to make ties deterministic).
///
/// Plan: build a bitmap of qualifying customers (a semi-join), build a hash table of the orders whose customer qualifies and whose
/// date passes, then scan lineitem once, probing by order key and summing into a second hash table. Smallest side first.
pub fn q3(t: &Tpch) -> Vec<Q3Row> {
    let day = date(1995, 3, 15);
    let building = SEGMENTS.iter().position(|&s| s == "BUILDING").unwrap() as u8;
    let o = &t.orders;
    let mut good_orders: HashMap<u32, (i32, u8)> = HashMap::new();
    for i in 0..o.custkey.len() {
        if o.orderdate[i] < day && t.customer.segment[o.custkey[i] as usize - 1] == building {
            good_orders.insert(i as u32 + 1, (o.orderdate[i], o.shippriority[i]));
        }
    }
    let l = &t.lineitem;
    let mut revenue: HashMap<u32, i128> = HashMap::new();
    for i in 0..l.shipdate.len() {
        if l.shipdate[i] > day && good_orders.contains_key(&l.orderkey[i]) {
            *revenue.entry(l.orderkey[i]).or_insert(0) += l.price[i] as i128 * (100 - l.discount[i] as i128);
        }
    }
    let mut rows: Vec<Q3Row> = revenue
        .into_iter()
        .map(|(k, rev)| {
            let (d, p) = good_orders[&k];
            Q3Row { orderkey: k, revenue: rev, orderdate: d, shippriority: p }
        })
        .collect();
    rows.sort_by(|a, b| b.revenue.cmp(&a.revenue).then(a.orderdate.cmp(&b.orderdate)).then(a.orderkey.cmp(&b.orderkey)));
    rows.truncate(10);
    rows
}
