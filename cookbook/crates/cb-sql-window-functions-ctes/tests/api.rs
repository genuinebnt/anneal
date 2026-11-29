//! The public API, used the way a reader would use it: write a window spec, a CTE and a ROLLUP, and run them.

use sql_window_functions_ctes::{
    Bound, Env, Frame, Mode, OrderKey, Query, Row, WFn, WindowSpec, grouping_fast, rollup,
    window_fast, window_naive, with_ctes,
};

#[test]
fn a_running_total_per_partition() {
    // SELECT SUM(v) OVER (PARTITION BY g ORDER BY t ROWS BETWEEN UNBOUNDED PRECEDING AND CURRENT ROW)
    let rows: Vec<Row> = [(1, 1, 5), (2, 1, 1), (1, 2, 7), (2, 2, 2), (1, 3, 1)]
        .iter()
        .map(|&(g, t, v)| vec![Some(g), Some(t), Some(v)])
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
            start: Bound::UnboundedPreceding,
            end: Bound::CurrentRow,
        }),
    };
    let sums = window_fast(&rows, &spec, &WFn::Sum(2));
    assert_eq!(
        sums,
        vec![Some(5.0), Some(1.0), Some(12.0), Some(3.0), Some(13.0)]
    );
    assert_eq!(sums, window_naive(&rows, &spec, &WFn::Sum(2)));
}

#[test]
fn a_cte_with_a_group_by() {
    let mut env = Env::default();
    env.tables
        .insert("sales".into(), vec![vec![1, 10], vec![2, 5], vec![1, 7]]);
    let per_region = Query::SumBy(Box::new(Query::Scan("sales".into())), 0, 1);
    let main = Query::FilterGt(Box::new(Query::Scan("totals".into())), 1, 6);
    assert_eq!(
        with_ctes(&[("totals", per_region)], &main, &mut env, true),
        vec![vec![1, 17]]
    );
}

#[test]
fn rollup_sorts_its_grand_total_first() {
    let rows: Vec<Row> = vec![vec![Some(1), Some(3)], vec![Some(2), Some(4)]];
    let out = grouping_fast(&rows, 1, 1, &rollup(1));
    assert_eq!(
        out.first(),
        Some(&(vec![None], 1, 7, 2)),
        "NULL sorts first"
    );
}
