use benchmark_harness_ycsb_tpch::tpch::*;
use std::collections::BTreeMap;
use tiny_sql_engine::{Database, Output, Value};

/// The reference: one plain struct per line item and the simplest code that could be right.
struct Line {
    orderkey: u32,
    qty: i128,
    price: i128,
    disc: i128,
    tax: i128,
    flag: u8,
    status: u8,
    ship: i32,
}

fn lines(t: &Tpch) -> Vec<Line> {
    let l = &t.lineitem;
    (0..l.orderkey.len())
        .map(|i| Line { orderkey: l.orderkey[i], qty: l.quantity[i] as i128, price: l.price[i] as i128, disc: l.discount[i] as i128, tax: l.tax[i] as i128, flag: l.returnflag[i], status: l.linestatus[i], ship: l.shipdate[i] })
        .collect()
}

#[test]
fn dates_count_days_from_1992() {
    assert_eq!(date(1992, 1, 1), 0);
    assert_eq!(date(1992, 3, 1), 31 + 29, "1992 is a leap year");
    assert_eq!(date(1993, 1, 1), 366);
    assert_eq!(date(1995, 3, 15), 366 + 365 + 365 + 31 + 28 + 14);
    assert_eq!(date(1998, 12, 1), 366 + 365 * 3 + 366 + 365 + 334, "six years of 1992 to 1997, then Jan to Nov 1998");
}

#[test]
fn the_generator_has_the_shape_of_the_specification() {
    let t = generate(0.004, 1);
    let (nc, no, nl) = (t.customer.segment.len(), t.orders.custkey.len(), t.lineitem.orderkey.len());
    assert_eq!((nc, no), (600, 6000));
    assert!((3.5..4.5).contains(&(nl as f64 / no as f64)), "about four line items per order: {}", nl as f64 / no as f64);
    assert!(t.orders.custkey.iter().all(|&c| (1..=nc as u32).contains(&c)));
    assert!(t.lineitem.orderkey.iter().all(|&k| (1..=no as u32).contains(&k)));
    let l = &t.lineitem;
    for i in 0..nl {
        let o = l.orderkey[i] as usize - 1;
        assert!(l.shipdate[i] > t.orders.orderdate[o], "a line ships after its order is placed");
        assert!((1..=50).contains(&l.quantity[i]) && l.discount[i] <= 10 && l.tax[i] <= 8);
        // received lines (A or R) must also have shipped (F): the receipt date is after the ship date
        if l.returnflag[i] != b'N' {
            assert_eq!(l.linestatus[i], b'F');
        }
    }
    let again = generate(0.004, 1);
    assert_eq!(again.lineitem.price, t.lineitem.price, "same seed, same data");
    assert_ne!(generate(0.004, 2).lineitem.price, t.lineitem.price);
}

#[test]
fn q1_matches_the_row_wise_reference() {
    let t = generate(0.004, 3);
    let limit = date(1998, 12, 1) - 90;
    let mut groups: BTreeMap<(u8, u8), Q1Row> = BTreeMap::new();
    for r in lines(&t).iter().filter(|r| r.ship <= limit) {
        let g = groups.entry((r.flag, r.status)).or_insert(Q1Row { returnflag: r.flag, linestatus: r.status, sum_qty: 0, sum_base_price: 0, sum_disc_price: 0, sum_charge: 0, sum_disc: 0, count: 0 });
        g.sum_qty += r.qty as u64;
        g.sum_base_price += r.price;
        g.sum_disc_price += r.price * (100 - r.disc);
        g.sum_charge += r.price * (100 - r.disc) * (100 + r.tax);
        g.sum_disc += r.disc as u64;
        g.count += 1;
    }
    let want: Vec<Q1Row> = groups.into_values().collect();
    let got = q1(&t);
    assert_eq!(got, want);
    assert_eq!(got.len(), 4, "A/F, N/F, N/O, R/F");
    assert!(got.iter().map(|r| r.count).sum::<u64>() > 0);
    // averages are sums over counts
    let g = &got[0];
    assert!((g.avg_qty() - 25.5).abs() < 1.5, "quantity is uniform 1 to 50: {}", g.avg_qty());
    assert!((g.avg_disc() - 0.05).abs() < 0.01);
}

#[test]
fn q6_matches_the_row_wise_reference() {
    let t = generate(0.004, 4);
    let (lo, hi) = (date(1994, 1, 1), date(1995, 1, 1));
    let want: i128 = lines(&t).iter().filter(|r| r.ship >= lo && r.ship < hi && r.disc >= 5 && r.disc <= 7 && r.qty < 24).map(|r| r.price * r.disc).sum();
    assert!(want > 0);
    assert_eq!(q6(&t), want);
}

#[test]
fn q3_matches_a_nested_loop_reference() {
    let t = generate(0.003, 5);
    let day = date(1995, 3, 15);
    let building = SEGMENTS.iter().position(|&s| s == "BUILDING").unwrap() as u8;
    let all = lines(&t);
    let mut want: Vec<Q3Row> = vec![];
    for (i, &c) in t.orders.custkey.iter().enumerate() {
        if t.orders.orderdate[i] < day && t.customer.segment[c as usize - 1] == building {
            // the slow way: every line item is tested for every qualifying order
            let rev: i128 = all.iter().filter(|l| l.orderkey == i as u32 + 1 && l.ship > day).map(|l| l.price * (100 - l.disc)).sum();
            if all.iter().any(|l| l.orderkey == i as u32 + 1 && l.ship > day) {
                want.push(Q3Row { orderkey: i as u32 + 1, revenue: rev, orderdate: t.orders.orderdate[i], shippriority: t.orders.shippriority[i] });
            }
        }
    }
    want.sort_by(|a, b| b.revenue.cmp(&a.revenue).then(a.orderdate.cmp(&b.orderdate)).then(a.orderkey.cmp(&b.orderkey)));
    want.truncate(10);
    let got = q3(&t);
    assert_eq!(got.len(), 10);
    assert_eq!(got, want);
    assert!(got.windows(2).all(|w| w[0].revenue >= w[1].revenue));
}

#[test]
fn empty_inputs_give_empty_answers() {
    let t = Tpch { customer: Customer::default(), orders: Orders::default(), lineitem: Lineitem::default() };
    assert!(q1(&t).is_empty());
    assert_eq!(q6(&t), 0);
    assert!(q3(&t).is_empty());
}

fn int(v: &Value) -> i128 {
    match v {
        Value::Int(i) => *i as i128,
        other => panic!("not an integer: {other:?}"),
    }
}

#[test]
fn q1_and_q6_agree_with_the_sql_engine() {
    // The engine has one GROUP BY column and aggregates over plain columns, so the derived values are stored as columns and the
    // flag and status are one text column. What is checked is the filtering, grouping and summing, by a second implementation.
    let t = generate(0.001, 6);
    let mut db = Database::default();
    db.execute("CREATE TABLE li (fs TEXT, qty INT, price INT, disc_price INT, charge INT, disc INT, ship INT, rev INT)").unwrap();
    let l = &t.lineitem;
    for chunk in (0..l.orderkey.len()).collect::<Vec<_>>().chunks(200) {
        let rows: Vec<String> = chunk
            .iter()
            .map(|&i| {
                let dp = l.price[i] * (100 - l.discount[i] as i64);
                format!(
                    "('{}{}', {}, {}, {}, {}, {}, {}, {})",
                    l.returnflag[i] as char,
                    l.linestatus[i] as char,
                    l.quantity[i],
                    l.price[i],
                    dp,
                    dp * (100 + l.tax[i] as i64),
                    l.discount[i],
                    l.shipdate[i],
                    l.price[i] * l.discount[i] as i64
                )
            })
            .collect();
        db.execute(&format!("INSERT INTO li VALUES {}", rows.join(", "))).unwrap();
    }
    let limit = date(1998, 12, 1) - 90;
    let Output::Rows { rows, .. } = db.execute(&format!("SELECT fs, SUM(qty), SUM(price), SUM(disc_price), SUM(charge), SUM(disc), COUNT(*) FROM li WHERE ship <= {limit} GROUP BY fs ORDER BY fs")).unwrap() else { panic!() };
    let mine = q1(&t);
    assert_eq!(rows.len(), mine.len());
    for (sql, m) in rows.iter().zip(&mine) {
        let key = format!("{}{}", m.returnflag as char, m.linestatus as char);
        assert_eq!(sql[0], Value::Text(key));
        assert_eq!(
            [int(&sql[1]), int(&sql[2]), int(&sql[3]), int(&sql[4]), int(&sql[5]), int(&sql[6])],
            [m.sum_qty as i128, m.sum_base_price, m.sum_disc_price, m.sum_charge, m.sum_disc as i128, m.count as i128]
        );
    }
    let (lo, hi) = (date(1994, 1, 1), date(1995, 1, 1));
    let Output::Rows { rows, .. } = db.execute(&format!("SELECT SUM(rev) FROM li WHERE ship >= {lo} AND ship < {hi} AND disc >= 5 AND disc <= 7 AND qty < 24")).unwrap() else { panic!() };
    assert_eq!(int(&rows[0][0]), q6(&t));
}

fn one_line_per_row(rows: &[(u32, u8, i64, u8, i32)]) -> Lineitem {
    // (orderkey, quantity, price, discount, shipdate); no tax, flag N, status O
    let mut l = Lineitem::default();
    for &(o, q, p, d, s) in rows {
        l.orderkey.push(o);
        l.quantity.push(q);
        l.price.push(p);
        l.discount.push(d);
        l.tax.push(0);
        l.returnflag.push(b'N');
        l.linestatus.push(b'O');
        l.shipdate.push(s);
    }
    l
}

#[test]
fn q3_boundaries_are_strict() {
    let day = date(1995, 3, 15);
    let building = SEGMENTS.iter().position(|&s| s == "BUILDING").unwrap() as u8;
    let t = Tpch {
        customer: Customer { segment: vec![building, 0] },
        orders: Orders {
            custkey: vec![1, 1, 1, 1, 2],
            orderdate: vec![day - 1, day, day - 1, day - 1, day - 1],
            shippriority: vec![0; 5],
        },
        lineitem: one_line_per_row(&[
            (1, 1, 1000, 0, day + 1), // qualifies
            (2, 1, 1000, 0, day + 1), // the order was placed on the day itself: excluded
            (3, 1, 1000, 0, day),     // shipped on the day: excluded (strictly after)
            (4, 1, 1000, 0, day + 1), // qualifies, and its other line is excluded from the revenue
            (4, 1, 5000, 0, day),
            (5, 1, 1000, 0, day + 1), // the wrong market segment
        ]),
    };
    let got = q3(&t);
    assert_eq!(got.iter().map(|r| r.orderkey).collect::<Vec<_>>(), vec![1, 4]);
    assert_eq!(got[1].revenue, 1000 * 100, "only the line that shipped after the day counts");
}

#[test]
fn q6_and_q1_boundaries() {
    let (lo, hi) = (date(1994, 1, 1), date(1995, 1, 1));
    let t = Tpch {
        customer: Customer::default(),
        orders: Orders::default(),
        lineitem: one_line_per_row(&[
            (1, 23, 1000, 5, lo),     // in: first day, discount 5, quantity 23
            (1, 23, 1000, 7, hi - 1), // in: last day, discount 7
            (1, 23, 1000, 6, lo - 1), // out: a day early
            (1, 23, 1000, 6, hi),     // out: the end is exclusive
            (1, 23, 1000, 4, lo),     // out: discount 4
            (1, 23, 1000, 8, lo),     // out: discount 8
            (1, 24, 1000, 6, lo),     // out: quantity 24
        ]),
    };
    assert_eq!(q6(&t), 1000 * 5 + 1000 * 7);
    let limit = date(1998, 12, 1) - 90;
    let t = Tpch { customer: Customer::default(), orders: Orders::default(), lineitem: one_line_per_row(&[(1, 1, 100, 0, limit), (1, 1, 100, 0, limit + 1)]) };
    assert_eq!(q1(&t)[0].count, 1, "the ship date limit is inclusive");
}
