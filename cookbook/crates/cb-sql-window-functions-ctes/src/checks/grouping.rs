//! Checks for grouping sets: one-pass derivation against per-set rescans on 200 tables, and the ROLLUP demo table.

use crate::Row;
use crate::checks::Rng;
use crate::grouping::{GRow, cube, grouping_fast, grouping_naive, rollup};

pub fn check_grouping_random() -> Vec<String> {
    let mut report = Vec::new();
    let mut rng = Rng(0x6209_0724_0006_4444);
    let mut null_data_groups = 0;
    for _ in 0..200 {
        let rows: Vec<Row> = (0..rng.below(40))
            .map(|_| {
                vec![
                    if rng.below(5) == 0 {
                        None
                    } else {
                        Some(rng.below(3) as i64)
                    },
                    Some(rng.below(3) as i64),
                    Some(rng.below(2) as i64),
                    Some(rng.below(100) as i64),
                ]
            })
            .collect();
        for sets in [
            rollup(3),
            cube(3),
            vec![vec![0], vec![1], vec![]],
            vec![vec![0, 2], vec![1, 2]],
        ] {
            let (a, b) = (
                grouping_fast(&rows, 3, 3, &sets),
                grouping_naive(&rows, 3, 3, &sets),
            );
            assert_eq!(a, b, "sets {sets:?}");
        }
        let r = grouping_fast(&rows, 3, 3, &rollup(3));
        if !rows.is_empty() {
            let total: i64 = rows.iter().map(|r| r[3].unwrap()).sum();
            let grand: Vec<&GRow> = r.iter().filter(|g| g.1 == 0b111).collect();
            assert_eq!(grand.len(), 1, "ROLLUP always ends in the grand total row");
            assert_eq!((grand[0].2, grand[0].3), (total, rows.len() as i64));
        }
        // A NULL in a grouped column with GROUPING bit 0 is DATA; with bit 1 it is a subtotal marker.
        null_data_groups += r
            .iter()
            .filter(|g| g.1 & 0b100 == 0 && g.0[0].is_none())
            .count();
    }
    assert_eq!(cube(4).len(), 16);
    assert_eq!(rollup(4).len(), 5);
    report.push(format!(
        "ROLLUP/CUBE/GROUPING SETS: one-pass derivation == per-set rescans on 200 tables ({null_data_groups} groups where a real NULL is told apart from a subtotal NULL by GROUPING())"
    ));
    report
}

pub fn check_grouping_demo() -> Vec<String> {
    let mut report = Vec::new();
    // SELECT region, product, SUM(sales) FROM s GROUP BY ROLLUP(region, product)
    let rows: Vec<Row> = [(1, 1, 10), (1, 2, 20), (2, 1, 5)]
        .iter()
        .map(|&(r, p, v)| vec![Some(r), Some(p), Some(v)])
        .collect();
    report.push(format!(
        "\nROLLUP(region, product) over {} rows (key = region,product; NULL = rolled up; g = GROUPING bits):",
        rows.len()
    ));
    for (key, g, s, c) in grouping_fast(&rows, 2, 2, &rollup(2)) {
        let f = |v: Option<i64>| v.map_or("NULL".to_string(), |x| x.to_string());
        report.push(format!(
            "  ({:>4}, {:>4})  g={g:02b}  sum={s:<3} count={c}",
            f(key[0]),
            f(key[1])
        ));
    }
    report
}
