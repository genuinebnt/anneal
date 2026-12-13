//! Projection and pushdown: the answers must equal a full scan filtered by hand, and the counters must show I/O avoided.

use parquet_arrow_format::{DataType, DictPolicy, Field, Op, ParquetFile, Predicate, Table, Value, WriteOptions, write_table};

/// 20 row groups of 500 rows. `ts` rises with the row number (so row groups cover disjoint ranges), `bucket` is random-looking,
/// `tag` has 8 distinct values, `payload` is a wide column nobody asks for, `edge` holds only the two extreme strings.
fn events() -> Table {
    let n = 10_000;
    let mut x = 88172645463325252u64;
    let mut rnd = move || {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        x
    };
    let ts: Vec<_> = (0..n).map(|i| Some(Value::Int64(1_000_000 + i as i64 * 10))).collect();
    let bucket: Vec<_> = (0..n).map(|_| Some(Value::Int64((rnd() % 1000) as i64))).collect();
    let tag: Vec<_> = (0..n).map(|i| Some(Value::Utf8(format!("tag-{}", i / 1250 % 8)))).collect();
    let payload: Vec<_> = (0..n).map(|_| Some(Value::Utf8(format!("{:016x}{:016x}", rnd(), rnd())))).collect();
    let edge: Vec<_> = (0..n).map(|i| Some(Value::Utf8(if i % 2 == 0 { "tag-0" } else { "tag-7" }.to_string()))).collect();
    let f = |name: &str, ty| Field { name: name.into(), ty, nullable: false };
    Table {
        fields: vec![f("ts", DataType::Int64), f("bucket", DataType::Int64), f("tag", DataType::Utf8), f("payload", DataType::Utf8), f("edge", DataType::Utf8)],
        columns: vec![ts, bucket, tag, payload, edge],
    }
}

fn file() -> (Table, Vec<u8>) {
    let t = events();
    let bytes = write_table(&t, &WriteOptions { row_group_rows: 500, page_rows: 100, dictionary: DictPolicy::Auto }).unwrap();
    (t, bytes)
}

fn expected(t: &Table, cols: &[usize], keep: impl Fn(usize) -> bool) -> Vec<Vec<Option<Value>>> {
    cols.iter().map(|&c| (0..t.num_rows()).filter(|&r| keep(r)).map(|r| t.columns[c][r].clone()).collect()).collect()
}

#[test]
fn projection_reads_only_the_requested_columns() {
    let (t, bytes) = file();
    let f = ParquetFile::open(&bytes).unwrap();
    let (all, all_stats) = f.scan(&[], &[]).unwrap();
    let (one, one_stats) = f.scan(&["ts"], &[]).unwrap();
    assert_eq!(one.columns[0], all.columns[0]);
    assert_eq!(one_stats.chunks_read, 20, "one chunk per row group");
    assert_eq!(all_stats.chunks_read, 100);
    assert!(one_stats.bytes_read * 4 < all_stats.bytes_read, "{} vs {}", one_stats.bytes_read, all_stats.bytes_read);
    assert_eq!(one.columns[0].to_values(), t.columns[0]);
}

#[test]
fn statistics_skip_row_groups_when_the_data_is_clustered() {
    let (t, bytes) = file();
    let f = ParquetFile::open(&bytes).unwrap();
    // ts covers 1_000_000 .. 1_100_000; rows 2000..2500 are exactly one row group.
    let (lo, hi) = (1_000_000 + 2000 * 10, 1_000_000 + 2500 * 10);
    let preds = [Predicate::new("ts", Op::Ge, Value::Int64(lo)), Predicate::new("ts", Op::Lt, Value::Int64(hi))];
    let (b, s) = f.scan(&["ts", "bucket"], &preds).unwrap();
    assert_eq!(b.columns.iter().map(|c| c.to_values()).collect::<Vec<_>>(), expected(&t, &[0, 1], |r| (2000..2500).contains(&r)));
    assert_eq!(s.skipped_by_statistics, 19, "{s:?}");
    assert_eq!(s.chunks_read, 2, "ts and bucket of the one surviving row group");
    let (_, full) = f.scan(&["ts", "bucket"], &[]).unwrap();
    assert!(s.bytes_read * 15 < full.bytes_read);
}

#[test]
fn statistics_cannot_help_when_values_are_scattered() {
    let (t, bytes) = file();
    let f = ParquetFile::open(&bytes).unwrap();
    let (b, s) = f.scan(&["ts"], &[Predicate::new("bucket", Op::Eq, Value::Int64(137))]).unwrap();
    assert_eq!(b.columns[0].to_values(), expected(&t, &[0], |r| t.columns[1][r] == Some(Value::Int64(137)))[0]);
    assert_eq!(s.skipped_by_statistics, 0, "every row group's bucket range is about 0..999");
    assert!(s.rows_returned > 0);
}

#[test]
fn the_dictionary_proves_a_value_absent_even_inside_min_and_max() {
    let (t, bytes) = file();
    let f = ParquetFile::open(&bytes).unwrap();
    // Every row group's `edge` chunk holds only "tag-0" and "tag-7", so min and max are those, and "tag-3" lies between them:
    // statistics cannot exclude it. The dictionary page lists the two values that exist, and answers no.
    let absent = Predicate::new("edge", Op::Eq, Value::Utf8("tag-3".into()));
    let (b, s) = f.scan(&["ts"], &[absent]).unwrap();
    assert_eq!(b.num_rows(), 0);
    assert_eq!((s.skipped_by_statistics, s.skipped_by_dictionary), (0, 20), "{s:?}");
    assert_eq!(s.chunks_read, 0, "no data page of any chunk was read");
    let (_, full) = f.scan(&["edge"], &[]).unwrap();
    assert!(s.bytes_read > 0 && s.bytes_read * 5 < full.bytes_read, "only the dictionary pages: {} of {}", s.bytes_read, full.bytes_read);
    // A value that is present reads the chunk once; the dictionary page is not paid for twice.
    let present = Predicate::new("edge", Op::Eq, Value::Utf8("tag-7".into()));
    let (b, s) = f.scan(&["ts"], &[present]).unwrap();
    assert_eq!(b.columns[0].to_values(), expected(&t, &[0], |r| r % 2 == 1)[0]);
    assert_eq!(s.skipped_by_dictionary, 0);
    let (_, both) = f.scan(&["ts", "edge"], &[]).unwrap();
    assert_eq!(s.bytes_read, both.bytes_read, "ts chunks plus edge chunks, each byte once");
}

#[test]
fn nothing_matching_reads_no_projected_columns() {
    let (_, bytes) = file();
    let f = ParquetFile::open(&bytes).unwrap();
    let (b, s) = f.scan(&["payload"], &[Predicate::new("bucket", Op::Gt, Value::Int64(5000))]).unwrap();
    assert_eq!(b.num_rows(), 0);
    assert_eq!(s.skipped_by_statistics, 20);
    assert_eq!(s.bytes_read, 0);
    // A value inside [min, max] that no row has: decoded, filtered to nothing, payload never read (late materialisation).
    let t = events();
    let absent = (0..1000i64).find(|v| !t.columns[1].contains(&Some(Value::Int64(*v))));
    if let Some(v) = absent {
        let (b, s) = f.scan(&["payload"], &[Predicate::new("bucket", Op::Eq, Value::Int64(v))]).unwrap();
        assert_eq!(b.num_rows(), 0);
        assert!(s.chunks_read <= 20, "only bucket chunks, never payload: {s:?}");
    }
}

#[test]
fn every_operator_agrees_with_a_row_by_row_filter() {
    let (t, bytes) = file();
    let f = ParquetFile::open(&bytes).unwrap();
    for (op, cmp) in [(Op::Eq, std::cmp::Ordering::Equal), (Op::Lt, std::cmp::Ordering::Less), (Op::Gt, std::cmp::Ordering::Greater)] {
        for v in [0i64, 137, 500, 999, 1500] {
            let (b, _) = f.scan(&["bucket"], &[Predicate::new("bucket", op, Value::Int64(v))]).unwrap();
            let want: Vec<_> = t.columns[1].iter().filter(|x| matches!(x, Some(Value::Int64(a)) if a.cmp(&v) == cmp)).cloned().collect();
            assert_eq!(b.columns[0].to_values(), want, "{op:?} {v}");
        }
    }
    for (op, keep) in [(Op::Le, (|a: i64, v: i64| a <= v) as fn(i64, i64) -> bool), (Op::Ge, |a, v| a >= v)] {
        let (b, _) = f.scan(&["bucket"], &[Predicate::new("bucket", op, Value::Int64(300))]).unwrap();
        assert_eq!(b.num_rows(), t.columns[1].iter().filter(|x| matches!(x, Some(Value::Int64(a)) if keep(*a, 300))).count());
    }
}
