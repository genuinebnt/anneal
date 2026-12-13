//! Shape 1: round trips over generated tables. Row counts sit ON the boundaries (one less, equal, one more than a page and a row
//! group), because that is where an encoder's "last partial chunk" code lives.
use dbtest_analytics::{same_table, table};
use dbtest_kit::Rng;
use parquet_arrow_format::{DictPolicy, ParquetFile, Table, WriteOptions, write_table};

fn read_back(bytes: &[u8], t: &Table) -> Table {
    let f = ParquetFile::open(bytes).unwrap();
    let (batch, stats) = f.scan(&[], &[]).unwrap();
    assert_eq!(stats.rows_returned, t.num_rows());
    Table { fields: f.schema().to_vec(), columns: batch.columns.iter().map(|c| c.to_values()).collect() }
}

#[test]
fn every_table_survives_write_then_read() {
    let (page, group) = (7usize, 21usize); // tiny, so every boundary is crossed with few rows
    let mut cases = 0;
    for rows in [0, 1, 2, page - 1, page, page + 1, group - 1, group, group + 1, 2 * group + 3, 100] {
        for dict in [DictPolicy::Never, DictPolicy::Auto, DictPolicy::Always] {
            for seed in 0..6 {
                let mut rng = Rng::new(seed * 1000 + rows as u64);
                let t = table(&mut rng, rows, true);
                let opts = WriteOptions { row_group_rows: group, page_rows: page, dictionary: dict };
                let bytes = write_table(&t, &opts).unwrap_or_else(|e| panic!("rows {rows} {dict:?}: write failed: {e}"));
                let back = read_back(&bytes, &t);
                same_table(&t, &back).unwrap_or_else(|e| panic!("rows {rows} {dict:?} seed {seed}: {e}"));
                cases += 1;
            }
        }
    }
    assert_eq!(cases, 11 * 3 * 6);
}

#[test]
fn writing_is_deterministic_and_the_options_do_not_change_the_data() {
    // Same table, same options: identical bytes (a file format that is not deterministic cannot be diffed or cached). Different
    // layout options: different bytes, identical rows.
    let t = table(&mut Rng::new(9), 95, true);
    let a = WriteOptions { row_group_rows: 20, page_rows: 5, dictionary: DictPolicy::Auto };
    let b = WriteOptions { row_group_rows: 50, page_rows: 13, dictionary: DictPolicy::Never };
    assert_eq!(write_table(&t, &a).unwrap(), write_table(&t, &a).unwrap());
    let (x, y) = (write_table(&t, &a).unwrap(), write_table(&t, &b).unwrap());
    assert_ne!(x, y);
    same_table(&read_back(&x, &t), &read_back(&y, &t)).unwrap();
}

#[test]
fn a_dictionary_pays_for_repeated_values_and_costs_for_unique_ones() {
    // A size property, not a content one: many repeats compress, all-unique values do not.
    use parquet_arrow_format::{DataType, Field, Value};
    let make = |f: &dyn Fn(usize) -> String| Table {
        fields: vec![Field { name: "s".into(), ty: DataType::Utf8, nullable: false }],
        columns: vec![(0..2000).map(|i| Some(Value::Utf8(f(i)))).collect()],
    };
    let o = |d| WriteOptions { row_group_rows: 2000, page_rows: 500, dictionary: d };
    let repeated = make(&|i| format!("category-number-{}", i % 4));
    let unique = make(&|i| format!("unique-value-{i:06}"));
    let (r_never, r_dict) = (write_table(&repeated, &o(DictPolicy::Never)).unwrap().len(), write_table(&repeated, &o(DictPolicy::Always)).unwrap().len());
    let (u_never, u_dict) = (write_table(&unique, &o(DictPolicy::Never)).unwrap().len(), write_table(&unique, &o(DictPolicy::Always)).unwrap().len());
    assert!(r_dict * 4 < r_never, "dictionary on 4 distinct values: {r_dict} vs {r_never}");
    assert!(u_dict * 10 > u_never * 9, "dictionary on unique values should not help: {u_dict} vs {u_never}");
}
