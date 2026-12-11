//! Write then read: random tables, every encoding path, and the bytes of a tiny file checked by hand.

use parquet_arrow_format::types::sample_table;
use parquet_arrow_format::{DataType, DictPolicy, Field, ParquetFile, Table, Value, WriteOptions, write_table};

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
}

fn random_table(rng: &mut Rng, rows: usize) -> Table {
    let types = [DataType::Bool, DataType::Int32, DataType::Int64, DataType::Float64, DataType::Utf8];
    let mut fields = Vec::new();
    let mut columns = Vec::new();
    for (i, &ty) in types.iter().enumerate() {
        for nullable in [false, true] {
            let cardinality = 1 + rng.next() % 12; // low cardinality triggers dictionaries, high does not
            let wide = rng.next().is_multiple_of(2);
            let null_pct = if nullable { rng.next() % 60 } else { 0 };
            fields.push(Field { name: format!("c{i}{}", if nullable { "n" } else { "r" }), ty, nullable });
            columns.push(
                (0..rows)
                    .map(|_| {
                        if rng.next() % 100 < null_pct {
                            return None;
                        }
                        let x = if wide { rng.next() % 1_000_000 } else { rng.next() % cardinality };
                        Some(match ty {
                            DataType::Bool => Value::Bool(x % 2 == 0),
                            DataType::Int32 => Value::Int32(x as i32 - 500),
                            DataType::Int64 => Value::Int64(x as i64 * 1_000_003 - 7),
                            DataType::Float64 => Value::Float64(x as f64 / 8.0 - 3.0),
                            DataType::Utf8 => Value::Utf8(format!("v{x}-{}", "é".repeat((x % 3) as usize))),
                        })
                    })
                    .collect(),
            );
        }
    }
    Table { fields, columns }
}

#[test]
fn random_tables_round_trip_under_every_dictionary_policy_and_layout() {
    let mut rng = Rng(2024);
    for case in 0..60 {
        let rows = (rng.next() % 700) as usize;
        let t = random_table(&mut rng, rows);
        for dictionary in [DictPolicy::Never, DictPolicy::Auto, DictPolicy::Always] {
            let o = WriteOptions { row_group_rows: 1 + (rng.next() % 300) as usize, page_rows: 1 + (rng.next() % 120) as usize, dictionary };
            let bytes = write_table(&t, &o).unwrap();
            let f = ParquetFile::open(&bytes).unwrap();
            assert_eq!(f.meta.num_rows as usize, rows);
            let (batch, stats) = f.scan(&[], &[]).unwrap();
            assert_eq!(stats.rows_returned, rows);
            for (i, field) in t.fields.iter().enumerate() {
                assert_eq!(batch.names[i], field.name);
                assert_eq!(batch.columns[i].to_values(), t.columns[i], "case {case} {dictionary:?} column {}", field.name);
                assert_eq!(batch.columns[i].null_count(), t.columns[i].iter().filter(|v| v.is_none()).count());
            }
        }
    }
}

#[test]
fn a_tiny_file_has_exactly_the_documented_shape() {
    let t = Table { fields: vec![Field { name: "x".into(), ty: DataType::Int32, nullable: false }], columns: vec![vec![Some(Value::Int32(1)), Some(Value::Int32(2))]] };
    let bytes = write_table(&t, &WriteOptions { dictionary: DictPolicy::Never, ..Default::default() }).unwrap();
    assert_eq!(&bytes[..4], b"PAR1");
    assert_eq!(&bytes[bytes.len() - 4..], b"PAR1");
    let footer_len = u32::from_le_bytes(bytes[bytes.len() - 8..bytes.len() - 4].try_into().unwrap()) as usize;
    assert_eq!(bytes.len(), 4 + page_len(&bytes[4..]) + footer_len + 8, "magic, one page, footer, length, magic: nothing else");
    // The page payload is the two values, PLAIN: little-endian i32 1 then 2 (a required column has no definition levels).
    let (_, used) = parquet_arrow_format::meta::decode_page_header(&bytes[4..]).unwrap();
    assert_eq!(&bytes[4 + used..4 + used + 8], &[1, 0, 0, 0, 2, 0, 0, 0]);
}

fn page_len(b: &[u8]) -> usize {
    let (h, used) = parquet_arrow_format::meta::decode_page_header(b).unwrap();
    used + h.compressed_size as usize
}

#[test]
fn dictionary_encoding_shrinks_repetitive_strings_and_not_unique_ones() {
    let rows = 5000;
    let mk = |f: &dyn Fn(usize) -> String| Table {
        fields: vec![Field { name: "s".into(), ty: DataType::Utf8, nullable: false }],
        columns: vec![(0..rows).map(|i| Some(Value::Utf8(f(i)))).collect()],
    };
    let repetitive = mk(&|i| format!("category-number-{}", i % 6));
    let unique = mk(&|i| format!("category-number-{i}"));
    let size = |t: &Table, d| write_table(t, &WriteOptions { dictionary: d, row_group_rows: rows, page_rows: rows }).unwrap().len();
    assert!(size(&repetitive, DictPolicy::Auto) * 5 < size(&repetitive, DictPolicy::Never), "6 distinct strings repeat 800 times");
    assert_eq!(size(&unique, DictPolicy::Auto), size(&unique, DictPolicy::Never), "Auto declines when values do not repeat");
    assert!(size(&unique, DictPolicy::Always) > size(&unique, DictPolicy::Never), "forcing a dictionary on unique values only adds the indices");
}

#[test]
fn nulls_cost_almost_nothing_when_they_come_in_runs() {
    let rows = 10_000;
    let col = |nulls: bool| -> Vec<Option<Value>> { (0..rows).map(|i| (!nulls || i < 100).then_some(Value::Int64(i as i64))).collect() };
    let mk = |c| Table { fields: vec![Field { name: "x".into(), ty: DataType::Int64, nullable: true }], columns: vec![c] };
    let o = WriteOptions { dictionary: DictPolicy::Never, row_group_rows: rows, page_rows: rows };
    let full = write_table(&mk(col(false)), &o).unwrap().len();
    let mostly_null = write_table(&mk(col(true)), &o).unwrap().len();
    assert!(mostly_null < full / 10, "{mostly_null} vs {full}: a NULL stores no value, and the level run is one RLE entry");
}

#[test]
fn damaged_files_are_errors_not_panics() {
    let bytes = write_table(&sample_table(120), &WriteOptions::default()).unwrap();
    assert!(ParquetFile::open(&bytes[..bytes.len() - 1]).is_err());
    assert!(ParquetFile::open(&bytes[..10]).is_err());
    let mut bad = bytes.clone();
    bad[bytes.len() - 6] = 0xFF; // corrupt the footer length
    assert!(ParquetFile::open(&bad).is_err());
    // Flip bytes inside the data: must be an Err or a wrong-but-safe result, never a panic or an out-of-bounds read.
    let mut rng = Rng(5);
    for _ in 0..300 {
        let mut b = bytes.clone();
        let at = 4 + (rng.next() as usize % (b.len() - 12));
        b[at] ^= 1 << (rng.next() % 8);
        if let Ok(f) = ParquetFile::open(&b) {
            let _ = f.scan(&[], &[]);
        }
    }
}
