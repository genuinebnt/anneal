//! Compressed bitmaps against plain position lists, 500 random queries against a table scan, and the size of the
//! indexes by cardinality and sort order.

use std::collections::HashMap;

use crate::Rng;
use crate::bitmap_index::{EqIndex, Indexes, Q, RangeIndex, Table, eval_row};
use crate::wah::Wah;

fn random_query(rng: &mut Rng, t: &Table, depth: u32) -> Q {
    if depth == 0 || rng.below(4) == 0 {
        let c = rng.below(t.cols.len() as u64) as usize;
        let card = t.card[c] as u64;
        return if rng.below(2) == 0 {
            Q::Eq(c, rng.below(card) as u32)
        } else {
            let (a, b) = (rng.below(card) as u32, rng.below(card) as u32);
            Q::Range(c, a.min(b), a.max(b))
        };
    }
    let kind = rng.below(3);
    let a = Box::new(random_query(rng, t, depth - 1));
    match kind {
        0 => Q::And(a, Box::new(random_query(rng, t, depth - 1))),
        1 => Q::Or(a, Box::new(random_query(rng, t, depth - 1))),
        _ => Q::Not(a),
    }
}

/// Compressed bitmaps against plain position lists: 9 edge sizes, then 300 random pairs of mixed density.
pub fn check_wah(rng: &mut Rng) {
    // Edge cases: empty, exactly one group, group boundary, long all-ones run, nbits not a multiple of 63.
    for nbits in [0usize, 1, 62, 63, 64, 126, 127, 1000, 63 * 5000 + 7] {
        let pos: Vec<u32> = (0..nbits as u32).filter(|_| rng.below(10) == 0).collect();
        let w = Wah::from_positions(pos.iter().copied(), nbits);
        assert_eq!(w.positions(), pos);
        assert_eq!(w.count_ones(), pos.len() as u64);
        let all = Wah::ones(nbits);
        assert_eq!(all.positions(), (0..nbits as u32).collect::<Vec<_>>());
        assert_eq!(
            w.not().positions(),
            (0..nbits as u32)
                .filter(|p| !pos.contains(p))
                .collect::<Vec<_>>()
        );
        assert_eq!(w.not().not(), w, "double negation is canonical");
    }
    // Random pairs with mixed density: dense, sparse, clustered.
    for _ in 0..300 {
        let nbits = 1 + rng.below(5000) as usize;
        let mk = |rng: &mut Rng| -> Vec<u32> {
            let (mode, p) = (rng.below(3), 1 + rng.below(60));
            (0..nbits as u32)
                .filter(|&i| {
                    if mode == 0 {
                        rng.below(100) < p
                    } else {
                        (i / 200) % 2 == (mode % 2) as u32 && rng.below(100) < p
                    }
                })
                .collect()
        };
        let (pa, pb) = (mk(rng), mk(rng));
        let (a, b) = (
            Wah::from_positions(pa.iter().copied(), nbits),
            Wah::from_positions(pb.iter().copied(), nbits),
        );
        let inter: Vec<u32> = pa.iter().copied().filter(|p| pb.contains(p)).collect();
        let mut uni = [pa.clone(), pb.clone()].concat();
        uni.sort_unstable();
        uni.dedup();
        assert_eq!(a.and(&b).positions(), inter);
        assert_eq!(a.or(&b).positions(), uni);
        assert_eq!(
            a.and_not(&b).positions(),
            pa.iter()
                .copied()
                .filter(|p| !pb.contains(p))
                .collect::<Vec<_>>()
        );
    }
    println!(
        "WAH: positions/count/NOT/AND/OR/AND-NOT verified on 9 edge sizes and 300 random bitmap pairs"
    );
}

fn gen_column(rng: &mut Rng, n: usize, card: u32, order: &str) -> Vec<u32> {
    match order {
        "random" => (0..n).map(|_| rng.below(card as u64) as u32).collect(),
        "sorted" => (0..n)
            .map(|i| (i as u64 * card as u64 / n as u64) as u32)
            .collect(),
        _ => {
            // clustered: the value changes only every ~1000 rows
            let mut cur = 0;
            (0..n)
                .map(|i| {
                    if i % 1000 == 0 {
                        cur = rng.below(card as u64) as u32;
                    }
                    cur
                })
                .collect()
        }
    }
}

/// The headline query and 500 random boolean/range queries on the bitmap indexes, each against a table scan.
pub fn check_queries(rng: &mut Rng) {
    const N: usize = 20_000;
    let card = vec![8u32, 20, 4];
    let cols: Vec<Vec<u32>> = card
        .iter()
        .zip(["random", "clustered", "sorted"])
        .map(|(&c, o)| gen_column(rng, N, c, o))
        .collect();
    let t = Table { cols, card };
    let eq: Vec<EqIndex> = (0..3)
        .map(|c| EqIndex::build(&t.cols[c], t.card[c]))
        .collect();
    let range = eq.iter().map(RangeIndex::build).collect();
    let ix = Indexes { eq, range };
    // The headline query from the docs: A = 3 AND (B = 1 OR NOT C = 0).
    let q = Q::And(
        Box::new(Q::Eq(0, 3)),
        Box::new(Q::Or(
            Box::new(Q::Eq(1, 1)),
            Box::new(Q::Not(Box::new(Q::Eq(2, 0)))),
        )),
    );
    let got = ix.eval(&q).positions();
    let want: Vec<u32> = (0..N)
        .filter(|&r| eval_row(&q, &t, r))
        .map(|r| r as u32)
        .collect();
    assert_eq!(got, want);
    println!(
        "A=3 AND (B=1 OR NOT C=0): {} of {N} rows, identical to a scan",
        got.len()
    );
    let (mut total, mut nonempty) = (0usize, 0);
    for _ in 0..500 {
        let q = random_query(rng, &t, 3);
        let res = ix.eval(&q);
        let want: Vec<u32> = (0..N)
            .filter(|&r| eval_row(&q, &t, r))
            .map(|r| r as u32)
            .collect();
        assert_eq!(res.positions(), want, "query {q:?}");
        assert_eq!(res.count_ones() as usize, want.len());
        total += want.len();
        nonempty += usize::from(!want.is_empty());
    }
    println!(
        "500 random boolean/range queries (depth <= 3): all equal a table scan ({nonempty} non-empty, {total} rows selected in total)"
    );
    assert!(nonempty > 100, "queries must not be trivially empty");
    // Range query cost: equality-encoded ORs k bitmaps, range-encoded touches two.
    let (e, r) = (ix.eq[1].range(3, 16), ix.range[1].range(3, 16));
    assert_eq!(e, r, "same answer, canonical compressed form");
}

/// Index sizes over 200 000 rows by cardinality and sort order, and the compression ratios they must show.
pub fn check_compression(rng: &mut Rng) {
    const N: usize = 200_000;
    println!(
        "\nbitmap index size over {N} rows (raw = one uncompressed bitmap per value = card * N / 8 bytes):"
    );
    println!(
        "{:>7} {:>10} {:>12} {:>12} {:>9} {:>14}",
        "card", "order", "raw bytes", "WAH equality", "ratio", "WAH range-enc"
    );
    let mut ratio: HashMap<(u32, &str), f64> = HashMap::new();
    for card in [2u32, 16, 256, 4096] {
        for order in ["random", "clustered", "sorted"] {
            let col = gen_column(rng, N, card, order);
            let eq = EqIndex::build(&col, card);
            for (v, m) in eq
                .maps
                .iter()
                .enumerate()
                .step_by((card as usize / 16).max(1))
            {
                let expect: Vec<u32> = (0..N as u32)
                    .filter(|&i| col[i as usize] == v as u32)
                    .collect();
                assert_eq!(m.positions(), expect);
            }
            let raw = card as usize * N / 8;
            let r = eq.bytes() as f64 / raw as f64;
            ratio.insert((card, order), r);
            let range = if card <= 256 {
                format!("{:>12}", RangeIndex::build(&eq).bytes())
            } else {
                format!("{:>12}", "(skipped)")
            };
            println!(
                "{card:>7} {order:>10} {raw:>12} {:>12} {:>8.1}% {range:>14}",
                eq.bytes(),
                100.0 * r
            );
        }
    }
    assert!(
        ratio[&(16, "sorted")] < 0.01,
        "sorted columns compress to a few words per value"
    );
    assert!(ratio[&(16, "clustered")] < ratio[&(16, "random")]);
    assert!(
        (0.9..1.2).contains(&ratio[&(2, "random")]),
        "dense random bitmaps are incompressible (~1 bit/row)"
    );
    assert!(
        ratio[&(4096, "random")] < 0.1,
        "sparse bitmaps compress hard"
    );
    assert!(ratio[&(256, "random")] < 0.6);
    println!(
        "  rule of thumb: ratio falls with sortedness/clustering and with cardinality (each bitmap gets sparser)"
    );
}
