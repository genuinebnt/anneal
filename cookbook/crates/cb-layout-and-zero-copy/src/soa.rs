//! Array of structs against struct of arrays, for a query that reads two of ten fields.
//!
//! An order has a price and a quantity, which every query reads, and an id, a timestamp, a trader name and some flags,
//! which only a few do. Stored as one 48-byte struct per order, a scan over price and quantity drags the other 40 bytes
//! through the cache with every 8 it needs, so five sixths of the memory traffic is wasted. Splitting the hot fields into
//! their own arrays makes the scan read only what it uses.

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Order {
    pub id: u64,
    pub ts: u64,
    pub trader: [u8; 16],
    pub price: u32,
    pub qty: u32,
    pub flags: u32,
}

/// The fields that are rarely read.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cold {
    pub id: u64,
    pub ts: u64,
    pub trader: [u8; 16],
    pub flags: u32,
}

/// The two fields every query reads, kept together because they are read together.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hot {
    pub price: u32,
    pub qty: u32,
}

/// All three layouts of the same orders.
pub struct Book {
    pub aos: Vec<Order>,
    pub prices: Vec<u32>,
    pub qtys: Vec<u32>,
    pub hot: Vec<Hot>,
    pub cold: Vec<Cold>,
}

pub fn make(n: usize, seed: u64) -> Book {
    let mut r = perf_measure::rng::Rng(seed);
    let aos: Vec<Order> = (0..n)
        .map(|i| {
            let x = r.next_u64();
            Order { id: i as u64, ts: 1_700_000_000_000 + i as u64, trader: [(x & 0xff) as u8; 16], price: (x >> 8) as u32 % 10_000, qty: (x >> 40) as u32 % 1000, flags: (x >> 20) as u32 & 0xf }
        })
        .collect();
    Book {
        prices: aos.iter().map(|o| o.price).collect(),
        qtys: aos.iter().map(|o| o.qty).collect(),
        hot: aos.iter().map(|o| Hot { price: o.price, qty: o.qty }).collect(),
        cold: aos.iter().map(|o| Cold { id: o.id, ts: o.ts, trader: o.trader, flags: o.flags }).collect(),
        aos,
    }
}

/// The total value (price times quantity) of orders priced at `min` or more. Written with a select, not a branch, so the
/// time does not depend on how predictable the prices are.
#[inline(never)]
pub fn value_aos(v: &[Order], min: u32) -> u64 {
    v.iter().map(|o| if o.price >= min { o.price as u64 * o.qty as u64 } else { 0 }).sum()
}

#[inline(never)]
pub fn value_soa(prices: &[u32], qtys: &[u32], min: u32) -> u64 {
    prices.iter().zip(qtys).map(|(&p, &q)| if p >= min { p as u64 * q as u64 } else { 0 }).sum()
}

#[inline(never)]
pub fn value_hot(v: &[Hot], min: u32) -> u64 {
    v.iter().map(|o| if o.price >= min { o.price as u64 * o.qty as u64 } else { 0 }).sum()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::mem::size_of;

    #[test]
    fn the_sizes_are_as_designed() {
        assert_eq!(size_of::<Order>(), 48);
        assert_eq!(size_of::<Hot>(), 8);
        assert_eq!(size_of::<Cold>(), 40);
    }

    #[test]
    fn the_three_layouts_give_the_same_answer_for_every_threshold() {
        let b = make(5000, 3);
        for min in [0, 1, 4999, 5000, 9999, 10_000, u32::MAX] {
            let want = value_aos(&b.aos, min);
            assert_eq!(value_soa(&b.prices, &b.qtys, min), want, "min {min}");
            assert_eq!(value_hot(&b.hot, min), want, "min {min}");
        }
        assert_eq!(value_aos(&b.aos, u32::MAX), 0);
        assert!(value_aos(&b.aos, 0) > 0);
    }

    #[test]
    fn splitting_loses_nothing() {
        let b = make(1000, 9);
        for (i, o) in b.aos.iter().enumerate() {
            assert_eq!((b.hot[i].price, b.hot[i].qty), (o.price, o.qty));
            assert_eq!(b.cold[i], Cold { id: o.id, ts: o.ts, trader: o.trader, flags: o.flags });
        }
    }
}
