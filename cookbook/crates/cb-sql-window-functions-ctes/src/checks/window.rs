//! Checks for window functions: the demo table (and the LAST_VALUE gotcha), 500 random tables against the naive
//! reference, and the sliding MIN timing (printed, never asserted).

use std::time::Instant;

use crate::Row;
use crate::checks::Rng;
use crate::checks::tables::{ALL_FNS, random_spec, random_table};
use crate::window::fast::window_fast;
use crate::window::naive::window_naive;
use crate::window::spec::{Bound, Frame, Mode, OrderKey, WFn, WindowSpec};

pub fn check_window_random() -> Vec<String> {
    let mut report = Vec::new();
    let mut rng = Rng(0x7A13_D0A5_0724_0001);
    let mut checks = 0;
    for t in 0..500 {
        let n = [0usize, 1, 2, 5, 12, 30][t % 6] + rng.below(8) as usize;
        let rows = random_table(&mut rng, n);
        for _ in 0..12 {
            let spec = random_spec(&mut rng);
            for f in ALL_FNS {
                assert_eq!(
                    window_fast(&rows, &spec, &f),
                    window_naive(&rows, &spec, &f),
                    "table {t} n={n} {f:?} {spec:?}\nrows={rows:?}"
                );
                checks += 1;
            }
        }
    }
    report.push(format!(
        "500 random tables x 12 random window specs x 14 functions: efficient == naive ({checks} comparisons)"
    ));
    report
}

pub fn check_window_demo() -> Vec<String> {
    let mut report = Vec::new();
    // Sales per region and day. SQL:
    //   SELECT day, amount, ROW_NUMBER() OVER w, RANK() OVER w, DENSE_RANK() OVER w,
    //          SUM(amount) OVER (w ROWS BETWEEN 1 PRECEDING AND CURRENT ROW), LAST_VALUE(amount) OVER w
    //   FROM sales WINDOW w AS (PARTITION BY region ORDER BY amount DESC)
    let rows: Vec<Row> = [(1, 50), (1, 70), (1, 70), (1, 20), (2, 10), (2, 30)]
        .iter()
        .map(|&(r, a)| vec![Some(r), Some(a)])
        .collect();
    let spec = WindowSpec {
        part: vec![0],
        order: vec![OrderKey {
            col: 1,
            desc: true,
            nulls_first: false,
        }],
        frame: None,
    };
    let sliding = WindowSpec {
        frame: Some(Frame {
            mode: Mode::Rows,
            start: Bound::Preceding(1),
            end: Bound::CurrentRow,
        }),
        ..spec.clone()
    };
    let whole = WindowSpec {
        frame: Some(Frame {
            mode: Mode::Rows,
            start: Bound::UnboundedPreceding,
            end: Bound::UnboundedFollowing,
        }),
        ..spec.clone()
    };
    let show = |v: Vec<Option<f64>>| {
        v.iter()
            .map(|x| x.map_or("NULL".to_string(), |f| format!("{f}")))
            .collect::<Vec<_>>()
            .join(" ")
    };
    report.push(format!(
        "region,amount rows: {:?}",
        rows.iter()
            .map(|r| (r[0].unwrap(), r[1].unwrap()))
            .collect::<Vec<_>>()
    ));
    report.push(format!(
        "ROW_NUMBER           : {}",
        show(window_fast(&rows, &spec, &WFn::RowNumber))
    ));
    report.push(format!(
        "RANK                 : {}",
        show(window_fast(&rows, &spec, &WFn::Rank))
    ));
    report.push(format!(
        "DENSE_RANK           : {}",
        show(window_fast(&rows, &spec, &WFn::DenseRank))
    ));
    report.push(format!(
        "SUM ROWS 1 PRECEDING : {}",
        show(window_fast(&rows, &sliding, &WFn::Sum(1)))
    ));
    report.push(format!(
        "LAST_VALUE (default) : {}   <- last PEER, not last row",
        show(window_fast(&rows, &spec, &WFn::LastValue(1)))
    ));
    report.push(format!(
        "LAST_VALUE (whole)   : {}",
        show(window_fast(&rows, &whole, &WFn::LastValue(1)))
    ));
    let f = |v: &[f64]| v.iter().map(|&x| Some(x)).collect::<Vec<_>>();
    assert_eq!(
        window_fast(&rows, &spec, &WFn::RowNumber),
        f(&[3., 1., 2., 4., 2., 1.])
    );
    assert_eq!(
        window_fast(&rows, &spec, &WFn::Rank),
        f(&[3., 1., 1., 4., 2., 1.])
    );
    assert_eq!(
        window_fast(&rows, &spec, &WFn::DenseRank),
        f(&[2., 1., 1., 3., 2., 1.])
    );
    assert_eq!(
        window_fast(&rows, &spec, &WFn::LastValue(1)),
        f(&[50., 70., 70., 20., 10., 30.]),
        "default frame stops at the last peer: each row sees itself"
    );
    assert_eq!(
        window_fast(&rows, &whole, &WFn::LastValue(1)),
        f(&[20., 20., 20., 20., 10., 10.])
    );
    report
}

#[allow(clippy::needless_range_loop)] // `i` is the sorted position: it sets the partition start and the frame
pub fn check_window_speed() -> Vec<String> {
    let mut report = Vec::new();
    let mut rng = Rng(0x5EED_0724_0002_5EED);
    let n = 120_000;
    let w = 1000i64;
    let rows: Vec<Row> = (0..n)
        .map(|i| {
            vec![
                Some((i / 12_000) as i64),
                Some(i as i64),
                Some(rng.below(1_000_000) as i64),
            ]
        })
        .collect();
    let spec = WindowSpec {
        part: vec![0],
        order: vec![OrderKey {
            col: 1,
            desc: false,
            nulls_first: false,
        }],
        frame: Some(Frame {
            mode: Mode::Rows,
            start: Bound::Preceding(w - 1),
            end: Bound::CurrentRow,
        }),
    };
    report.push(format!(
        "\nsliding MIN over ROWS {} PRECEDING, {n} rows in 10 partitions:",
        w - 1
    ));
    let t = Instant::now();
    let fast = window_fast(&rows, &spec, &WFn::Min(2));
    let t_fast = t.elapsed().as_secs_f64();
    // Naive per-frame rescan on the already sorted layout (rows are generated in partition/order order).
    let t = Instant::now();
    let mut naive = vec![None; n];
    for i in 0..n {
        let part_start = (i / 12_000) * 12_000;
        let lo = part_start.max(i.saturating_sub(w as usize - 1));
        naive[i] = (lo..=i).filter_map(|j| rows[j][2]).min().map(|v| v as f64);
    }
    let t_naive = t.elapsed().as_secs_f64();
    assert_eq!(fast, naive);
    let t = Instant::now();
    let sum = window_fast(
        &rows,
        &WindowSpec {
            frame: spec.frame,
            ..spec.clone()
        },
        &WFn::Sum(2),
    );
    report.push(format!(
        "  segment tree {:>8.1} ms   naive rescan {:>8.1} ms   (prefix-sum SUM: {:.1} ms, checksum {:.0})",
        t_fast * 1e3,
        t_naive * 1e3,
        t.elapsed().as_secs_f64() * 1e3,
        sum.iter().flatten().sum::<f64>()
    ));
    report
}
