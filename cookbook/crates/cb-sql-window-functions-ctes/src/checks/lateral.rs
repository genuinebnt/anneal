//! LATERAL and correlated subqueries, written as nested loops with the outer row as a parameter: top-2 per customer
//! against the ROW_NUMBER formulation, and a correlated MAX against its decorrelated (one pass) form.

use std::collections::{HashMap, HashSet};

use crate::Row;
use crate::checks::Rng;
use crate::cte::IRow;
use crate::window::fast::window_fast;
use crate::window::spec::{OrderKey, WFn, WindowSpec};

pub fn check_lateral() -> Vec<String> {
    let mut report = Vec::new();
    let mut rng = Rng(0x1A7E_0724_0005_3333);
    let mut corr_runs = 0usize;
    for _ in 0..300 {
        let nc = 1 + rng.below(6) as usize;
        // orders(id, cust, amount); amounts tie often so the tie-break by id matters
        let orders: Vec<IRow> = (0..rng.below(25))
            .map(|i| {
                vec![
                    i as i64,
                    rng.below(nc as u64 + 2) as i64,
                    rng.below(5) as i64,
                ]
            })
            .collect();
        // SELECT c.id, o.id FROM customers c, LATERAL (SELECT id FROM orders o WHERE o.cust = c.id ORDER BY amount DESC, id LIMIT 2) o
        let mut lateral: Vec<(i64, i64)> = vec![];
        for c in 0..nc as i64 {
            corr_runs += 1; // the subquery body runs once per outer row
            let mut inner: Vec<&IRow> = orders.iter().filter(|o| o[1] == c).collect();
            inner.sort_by_key(|o| (std::cmp::Reverse(o[2]), o[0]));
            lateral.extend(inner.iter().take(2).map(|o| (c, o[0])));
        }
        // The same question as a window function: ROW_NUMBER() OVER (PARTITION BY cust ORDER BY amount DESC, id) <= 2
        let rows: Vec<Row> = orders
            .iter()
            .map(|o| o.iter().map(|&v| Some(v)).collect())
            .collect();
        let spec = WindowSpec {
            part: vec![1],
            order: vec![
                OrderKey {
                    col: 2,
                    desc: true,
                    nulls_first: false,
                },
                OrderKey {
                    col: 0,
                    desc: false,
                    nulls_first: false,
                },
            ],
            frame: None,
        };
        let rn = window_fast(&rows, &spec, &WFn::RowNumber);
        let mut via_window: Vec<(i64, i64)> = (0..orders.len())
            .filter(|&i| rn[i].unwrap() <= 2.0 && orders[i][1] < nc as i64)
            .map(|i| (orders[i][1], orders[i][0]))
            .collect();
        lateral.sort();
        via_window.sort();
        assert_eq!(lateral, via_window, "LATERAL top-2 == ROW_NUMBER <= 2");
        // LEFT JOIN LATERAL keeps customers without orders, padded with NULL.
        let with_orders: HashSet<i64> = lateral.iter().map(|p| p.0).collect();
        let left_rows = lateral.len() + (0..nc as i64).filter(|c| !with_orders.contains(c)).count();
        assert!(
            left_rows >= nc,
            "every customer appears at least once in the LEFT lateral join"
        );
        // Correlated scalar subquery (SELECT MAX(amount) FROM orders WHERE cust = c.id) vs decorrelated GROUP BY + join.
        let correlated: Vec<Option<i64>> = (0..nc as i64)
            .map(|c| orders.iter().filter(|o| o[1] == c).map(|o| o[2]).max())
            .collect();
        let mut grouped: HashMap<i64, i64> = HashMap::new(); // one pass over orders instead of one per customer
        for o in &orders {
            let e = grouped.entry(o[1]).or_insert(i64::MIN);
            *e = (*e).max(o[2]);
        }
        let decorrelated: Vec<Option<i64>> =
            (0..nc as i64).map(|c| grouped.get(&c).copied()).collect();
        assert_eq!(correlated, decorrelated);
    }
    report.push(format!(
        "LATERAL top-2 per customer == ROW_NUMBER formulation; decorrelated MAX == correlated on 300 instances (correlated body ran {corr_runs}x, decorrelated: 300 passes)"
    ));
    report
}
