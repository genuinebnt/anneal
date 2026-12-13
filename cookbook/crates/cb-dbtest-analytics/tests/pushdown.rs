//! Shape 3: pushdown soundness. Skipping row groups by statistics, pages by dictionaries, and rows by filtering is an OPTIMIZATION:
//! it must never change an answer. The oracle: read everything, filter by hand. Predicates are drawn from the values that break
//! statistics: the exact min and max of a group, one beyond them, NULLs, and the type's extremes.
use dbtest_analytics::table;
use dbtest_kit::Rng;
use parquet_arrow_format::{DictPolicy, Op, ParquetFile, Predicate, Table, Value, WriteOptions, write_table};

fn oracle(t: &Table, preds: &[(usize, Op, Value)]) -> Vec<usize> {
    (0..t.num_rows())
        .filter(|&r| {
            preds.iter().all(|(c, op, v)| match &t.columns[*c][r] {
                None => false, // a NULL never matches a comparison
                Some(x) => keeps(*op, v, x),
            })
        })
        .collect()
}

/// The definition of a comparison, written again here so the oracle does not call the reader's own code.
fn keeps(op: Op, lit: &Value, x: &Value) -> bool {
    use std::cmp::Ordering::*;
    match x.compare(lit) {
        None => false, // NaN: no order, never matches
        Some(o) => match op {
            Op::Eq => o == Equal,
            Op::Lt => o == Less,
            Op::Le => o != Greater,
            Op::Gt => o == Greater,
            Op::Ge => o != Less,
        },
    }
}

fn pick_literal(rng: &mut Rng, t: &Table, c: usize) -> Value {
    // half the time an actual value from the column (so Eq and boundaries hit), otherwise an extreme of the type
    let present: Vec<&Value> = t.columns[c].iter().flatten().collect();
    if !present.is_empty() && rng.chance(60) {
        return (*rng.pick(&present)).clone();
    }
    match t.fields[c].ty {
        parquet_arrow_format::DataType::Bool => Value::Bool(rng.chance(50)),
        parquet_arrow_format::DataType::Int32 => Value::Int32(*rng.pick(&dbtest_analytics::I32_EDGES)),
        parquet_arrow_format::DataType::Int64 => Value::Int64(*rng.pick(&dbtest_analytics::I64_EDGES)),
        parquet_arrow_format::DataType::Float64 => Value::Float64(*rng.pick(&dbtest_analytics::F64_EDGES)),
        parquet_arrow_format::DataType::Utf8 => Value::Utf8(rng.pick(&dbtest_analytics::STRINGS).to_string()),
    }
}

#[test]
fn every_pushed_down_scan_equals_a_full_scan_filtered_by_hand() {
    let mut skipped_any = 0;
    let mut checked = 0;
    for seed in 0..150u64 {
        let mut rng = Rng::new(seed);
        let rows = *rng.pick(&[50usize, 200, 333]);
        let t = table(&mut rng, rows, false); // no NaN: the oracle's `==` on floats would not match a NaN either way, see below
        let dict = *rng.pick(&[DictPolicy::Never, DictPolicy::Auto, DictPolicy::Always]);
        let bytes = write_table(&t, &WriteOptions { row_group_rows: 40, page_rows: 9, dictionary: dict }).unwrap();
        let f = ParquetFile::open(&bytes).unwrap();
        for _ in 0..25 {
            let n = 1 + rng.below(2) as usize;
            let preds: Vec<(usize, Op, Value)> = (0..n)
                .map(|_| {
                    let c = rng.below(5) as usize; // the five typed columns
                    (c, *rng.pick(&[Op::Eq, Op::Lt, Op::Le, Op::Gt, Op::Ge]), pick_literal(&mut rng, &t, c))
                })
                .collect();
            let ps: Vec<Predicate> = preds.iter().map(|(c, op, v)| Predicate::new(&t.fields[*c].name, *op, v.clone())).collect();
            let want_rows = oracle(&t, &preds);
            let (batch, stats) = f.scan(&[], &ps).unwrap_or_else(|e| panic!("seed {seed}: {e}"));
            for (ci, col) in batch.columns.iter().enumerate() {
                let want: Vec<Option<Value>> = want_rows.iter().map(|&r| t.columns[ci][r].clone()).collect();
                assert_eq!(col.to_values(), want, "seed {seed} {dict:?}: column {} for {preds:?}", t.fields[ci].name);
            }
            assert_eq!(stats.rows_returned, want_rows.len());
            skipped_any += (stats.skipped_by_statistics + stats.skipped_by_dictionary > 0) as usize;
            checked += 1;
        }
    }
    // soundness without effect is not interesting: the test must also have exercised the skipping code
    assert!(skipped_any * 10 > checked, "statistics or dictionaries skipped something in only {skipped_any} of {checked} scans");
}

#[test]
fn nan_is_never_equal_to_anything_and_never_pruned_wrongly() {
    // NaN has no order, so it never matches a comparison, and it must not poison the group's min and max either: if a NaN became
    // the "max", `x > 50` could skip a group holding 55.0. (The writer omits min/max for such groups; keeping the min/max of the
    // other values would also be sound, because NaN matches nothing. Both are fine. This test pins the behaviour, not the choice.)
    use parquet_arrow_format::{DataType, Field};
    let col: Vec<Option<Value>> = (0..60).map(|i| Some(Value::Float64(if i % 10 == 3 { f64::NAN } else { i as f64 }))).collect();
    let t = Table { fields: vec![Field { name: "x".into(), ty: DataType::Float64, nullable: false }], columns: vec![col] };
    let bytes = write_table(&t, &WriteOptions { row_group_rows: 20, page_rows: 5, dictionary: DictPolicy::Never }).unwrap();
    let f = ParquetFile::open(&bytes).unwrap();
    for (op, lit) in [(Op::Gt, 50.0), (Op::Lt, 3.5), (Op::Eq, 13.0), (Op::Ge, 0.0)] {
        let (b, _) = f.scan(&[], &[Predicate::new("x", op, Value::Float64(lit))]).unwrap();
        let want: Vec<_> = (0..60).filter(|&i| i % 10 != 3).filter(|&i| keeps(op, &Value::Float64(lit), &Value::Float64(i as f64))).collect();
        assert_eq!(b.num_rows(), want.len(), "{op:?} {lit}");
    }
}

#[test]
fn statistics_help_exactly_when_the_data_is_clustered() {
    // Efficiency, asserted as a counter, not as a time: sorted data lets min/max skip almost every group; shuffled data cannot.
    use parquet_arrow_format::{DataType, Field};
    let sorted: Vec<Option<Value>> = (0..4000).map(|i| Some(Value::Int64(i))).collect();
    let mut shuffled: Vec<i64> = (0..4000).collect();
    Rng::new(2).shuffle(&mut shuffled);
    let mk = |c: Vec<Option<Value>>| Table { fields: vec![Field { name: "k".into(), ty: DataType::Int64, nullable: false }], columns: vec![c] };
    let o = WriteOptions { row_group_rows: 200, page_rows: 50, dictionary: DictPolicy::Never };
    let p = [Predicate::new("k", Op::Ge, Value::Int64(1000)), Predicate::new("k", Op::Lt, Value::Int64(1100))];
    let s_bytes = write_table(&mk(sorted), &o).unwrap();
    let r_bytes = write_table(&mk(shuffled.into_iter().map(|v| Some(Value::Int64(v))).collect()), &o).unwrap();
    let (_, s) = ParquetFile::open(&s_bytes).unwrap().scan(&[], &p).unwrap();
    let (_, r) = ParquetFile::open(&r_bytes).unwrap().scan(&[], &p).unwrap();
    assert_eq!(s.rows_returned, 100);
    assert_eq!(r.rows_returned, 100);
    assert!(s.skipped_by_statistics >= 18, "sorted: {s:?}");
    assert!(r.skipped_by_statistics <= 2, "shuffled: {r:?}");
}
