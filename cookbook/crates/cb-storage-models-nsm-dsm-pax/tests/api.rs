//! The public API, used the way a reader would use it: store rows in each layout and cost the same query on each.

use storage_models_nsm_dsm_pax::{Dsm, Layout, Meter, Nsm, Pax, Pred, Row, Val};

fn rows(n: u64) -> Vec<Row> {
    (0..n)
        .map(|i| Row {
            id: i,
            qty: (i % 1000) as u32,
            price: i as i64 * 3 - 500,
            cat: ["books", "toys", "pets"][i as usize % 3].to_string(),
            name: format!("item{i}"),
        })
        .collect()
}

fn layouts(rows: &[Row]) -> Vec<Box<dyn Layout>> {
    let mut ls: Vec<Box<dyn Layout>> = vec![
        Box::new(Nsm::new()),
        Box::new(Dsm::new()),
        Box::new(Pax::new(false)),
        Box::new(Pax::new(true)),
    ];
    for l in &mut ls {
        rows.iter().for_each(|r| _ = l.insert(r));
        l.finish();
    }
    ls
}

#[test]
fn every_layout_returns_the_same_answers() {
    let rows = rows(5000);
    for l in layouts(&rows) {
        let mut m = Meter::default();
        let toys = l.select(3, &Pred::EqStr("toys".into()), &mut m);
        assert_eq!(toys.len(), (1..5000).step_by(3).count(), "{}", l.name());
        assert_eq!(
            l.project(&[7], &[4], &mut m),
            vec![vec![Val::S("item7".into())]],
            "{}",
            l.name()
        );
        let cheap = l.select(1, &Pred::GtNum(997), &mut m);
        assert_eq!(
            cheap.len(),
            10,
            "{}: qty 998 and 999, five times each",
            l.name()
        );
    }
}

#[test]
fn the_meter_shows_why_columns_scan_fast() {
    let rows = rows(5000);
    let ls = layouts(&rows);
    let lines: Vec<usize> = ls
        .iter()
        .map(|l| {
            let mut m = Meter::default();
            l.sum_col(1, &mut m);
            m.lines()
        })
        .collect();
    assert!(
        lines[1] * 3 < lines[0],
        "DSM reads far fewer cache lines than NSM"
    );
    assert!(lines[2] * 3 < lines[0], "and so does PAX");
}
