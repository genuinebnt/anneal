//! The demo: write a table, print the file's anatomy, scan it with and without pushdown, and show the Arrow buffers.

use parquet_arrow_format::arrow::{Array, compute};
use parquet_arrow_format::types::sample_table;
use parquet_arrow_format::{DataType, DictPolicy, Field, Op, ParquetFile, Predicate, Table, Value, WriteOptions, write_table};

fn main() {
    // 1. A small file and its anatomy.
    let bytes = write_table(&sample_table(300), &WriteOptions { row_group_rows: 100, page_rows: 50, dictionary: DictPolicy::Auto }).unwrap();
    let f = ParquetFile::open(&bytes).unwrap();
    println!("{} bytes, {} rows, {} row groups, written by {:?}", bytes.len(), f.meta.num_rows, f.meta.row_groups.len(), f.meta.created_by);
    println!("schema: {}", f.schema().iter().map(|s| format!("{}:{:?}{}", s.name, s.ty, if s.nullable { "?" } else { "" })).collect::<Vec<_>>().join("  "));
    let rg = &f.meta.row_groups[0];
    println!("row group 0 ({} rows):", rg.num_rows);
    for c in &rg.columns {
        let st = c.stats.as_ref().unwrap();
        let show = |b: &Option<Vec<u8>>| b.as_ref().and_then(|b| Value::from_plain(c.ty, b)).map_or("-".to_string(), |v| format!("{v:?}"));
        println!(
            "  {:<6} bytes {:>5}..{:<5} dictionary {:<5} min {:<18} max {:<18} nulls {}",
            c.name,
            c.start(),
            c.start() + c.total_compressed,
            c.dictionary_page_offset.is_some(),
            show(&st.min),
            show(&st.max),
            st.null_count.unwrap()
        );
    }

    // 2. Pushdown, counted.
    let n = 20_000;
    let t = Table {
        fields: vec![
            Field { name: "ts".into(), ty: DataType::Int64, nullable: false },
            Field { name: "level".into(), ty: DataType::Utf8, nullable: false },
            Field { name: "message".into(), ty: DataType::Utf8, nullable: false },
        ],
        columns: vec![
            (0..n).map(|i| Some(Value::Int64(i as i64))).collect(),
            (0..n).map(|i| Some(Value::Utf8(["INFO", "WARN", "ERROR"][i % 3].into()))).collect(),
            (0..n).map(|i| Some(Value::Utf8(format!("request {i} handled by worker {} in {} ms", i % 17, (i * 7) % 300)))).collect(),
        ],
    };
    let big = write_table(&t, &WriteOptions { row_group_rows: 2000, page_rows: 500, dictionary: DictPolicy::Auto }).unwrap();
    let f = ParquetFile::open(&big).unwrap();
    println!("\nlog table: {} rows, {} bytes in {} row groups", n, big.len(), f.meta.row_groups.len());
    let window = [Predicate::new("ts", Op::Ge, Value::Int64(6000)), Predicate::new("ts", Op::Lt, Value::Int64(6500))];
    let mut results = Vec::new();
    for (label, cols, preds) in [
        ("SELECT * (everything)", vec![], vec![]),
        ("SELECT ts", vec!["ts"], vec![]),
        ("SELECT message WHERE ts in [6000, 6500)", vec!["message"], window.to_vec()),
        ("SELECT ts WHERE level = 'FATAL'", vec!["ts"], vec![Predicate::new("level", Op::Eq, Value::Utf8("FATAL".into()))]),
    ] {
        let (b, s) = f.scan(&cols, &preds).unwrap();
        results.push((b.num_rows(), s.bytes_read));
        println!("  {label:<42} rows {:>5}  bytes read {:>7}  skipped by stats {:>2}, by dictionary {:>2}", b.num_rows(), s.bytes_read, s.skipped_by_statistics, s.skipped_by_dictionary);
    }

    assert_eq!(results[0].0, n);
    assert!(results[1].1 * 6 < results[0].1, "one column of three, and the cheap one");
    assert_eq!(results[2].0, 500);
    assert!(results[2].1 * 8 < results[0].1, "statistics skipped 9 of 10 row groups");
    assert_eq!(results[3], (0, results[3].1));
    assert!(results[3].1 * 1000 < results[0].1, "only dictionary pages were read");

    // 3. Arrow buffers.
    let (b, _) = f.scan(&["ts", "level"], &window).unwrap();
    let Array::Utf8(level) = b.column("level").unwrap() else { unreachable!() };
    let Array::Int64(ts) = b.column("ts").unwrap() else { unreachable!() };
    println!("\nArrow batch of {} rows: ts sum {:?}, ts min/max {:?}", b.num_rows(), compute::sum_i64(ts), compute::min_max(ts));
    let head = level.slice(0, 4);
    println!("level[0..4] = {:?}, offsets {:?}, data bytes {}", (0..4).map(|i| head.get(i).unwrap()).collect::<Vec<_>>(), head.offsets(), level.data_bytes());
    println!("all assertions passed");
}
