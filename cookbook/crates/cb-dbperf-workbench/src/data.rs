//! Seeded tables. The same bytes on every run and machine.

use perf_measure::rng::Rng;

/// A row as a row store keeps it: the four fields the query needs plus the columns it does not (a note, a status),
/// which still travel through the cache with the hot fields. 64 bytes: one cache line per row.
#[derive(Clone, Copy)]
#[repr(C)]
pub struct OrderRow {
    pub cust: u32,
    pub day: u32,
    pub qty: u32,
    pub price: u32,
    pub cold: [u8; 48],
}

pub struct Orders {
    pub rows: Vec<OrderRow>,
    // The same data as columns.
    pub cust: Vec<u32>,
    pub day: Vec<u32>,
    pub qty: Vec<u32>,
    pub price: Vec<u32>,
}

pub struct Customers {
    /// (id, region). Ids are sparse (multiples of 3 plus an offset) so a direct array index is not an option.
    pub rows: Vec<(u32, u8)>,
}

pub const REGIONS: usize = 16;
pub const DAYS: u32 = 3650;

pub fn customers(n: usize) -> Customers {
    let mut rng = Rng(7);
    let rows = (0..n as u32).map(|i| (i * 3 + 11, rng.below(REGIONS as u64) as u8)).collect();
    Customers { rows }
}

/// `n` orders. 1 in 100 refers to a customer that does not exist. Customer choice is skewed: half the orders come from
/// the first 10 percent of customers, as real traffic does.
pub fn orders(n: usize, customers: &Customers) -> Orders {
    let mut rng = Rng(42);
    let m = customers.rows.len() as u64;
    let mut o = Orders { rows: Vec::with_capacity(n), cust: vec![], day: vec![], qty: vec![], price: vec![] };
    for _ in 0..n {
        let cust = if rng.below(100) == 0 {
            1 // not an id: ids are 11, 14, 17, ...
        } else {
            let k = if rng.below(2) == 0 { rng.below((m / 10).max(1)) } else { rng.below(m) };
            customers.rows[k as usize].0
        };
        let (day, qty, price) = (rng.below(DAYS as u64) as u32, 1 + rng.below(20) as u32, 1 + rng.below(1000) as u32);
        o.rows.push(OrderRow { cust, day, qty, price, cold: [0; 48] });
        o.cust.push(cust);
        o.day.push(day);
        o.qty.push(qty);
        o.price.push(price);
    }
    o
}
