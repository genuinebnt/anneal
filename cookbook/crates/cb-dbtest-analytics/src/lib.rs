//! RECIPE 4207 (database testing): testing a columnar file format: round trips, codecs, pushdown and hostile bytes.
//! LEVEL: advanced
//! Use in: any file format, wire protocol or on-disk page layout you write: the shapes are the same.
//!
//! WHAT: a file format has an encoder, a decoder, and a reader that tries to skip work. Four kinds of promise:
//! (1) ROUND TRIP: `decode(encode(x)) == x` for every x, including the awkward ones; (2) CODEC LAWS: sizes and boundaries that
//! follow from the encoding; (3) PUSHDOWN SOUNDNESS: skipping with statistics must never drop a row a full scan would keep;
//! (4) HOSTILE INPUT: any bytes at all must give an error or a value, never a crash. A fifth, INTEROPERABILITY, is checked by
//! reading files another implementation wrote.
//!
//! HOW: `gen` makes random tables whose size sits on the boundaries of row groups and pages and whose values are the ones
//! that break encoders: extremes, NaN, empty strings, repeated values, long runs, a column of only NULLs. `same_table` compares
//! two tables treating NaN as equal to itself (so a test can say "the same bits came back").
//!
//! VERIFIED: `cargo test --release -p cb-dbtest-analytics`.
//!
//! Read: https://parquet.apache.org/docs/file-format/ (the format), https://github.com/apache/parquet-testing (shared test
//! files that every Parquet implementation reads; from memory, UNVERIFIED) and https://arrow.apache.org/docs/format/Columnar.html

use dbtest_kit::Rng;
use parquet_arrow_format::{DataType, Field, Table, Value};

pub const I64_EDGES: [i64; 7] = [i64::MIN, i64::MIN + 1, -1, 0, 1, i64::MAX - 1, i64::MAX];
pub const I32_EDGES: [i32; 5] = [i32::MIN, -1, 0, 1, i32::MAX];
pub const F64_EDGES: [f64; 9] = [0.0, -0.0, 1.0, -1.0, f64::MIN_POSITIVE, f64::MAX, f64::MIN, f64::INFINITY, f64::NEG_INFINITY];
pub const STRINGS: [&str; 6] = ["", "a", "ab", "zzzzzzzzzzzzzzzzzzzzzzzzzz", "h\u{e9}llo", "\u{1F600}\u{1F600}"];

fn value(rng: &mut Rng, ty: DataType, nan: bool) -> Value {
    match ty {
        DataType::Bool => Value::Bool(rng.chance(50)),
        DataType::Int32 => Value::Int32(if rng.chance(40) { *rng.pick(&I32_EDGES) } else { rng.below(20) as i32 - 10 }),
        DataType::Int64 => Value::Int64(if rng.chance(40) { *rng.pick(&I64_EDGES) } else { rng.below(20) as i64 }),
        DataType::Float64 => Value::Float64(if nan && rng.chance(8) { f64::NAN } else if rng.chance(40) { *rng.pick(&F64_EDGES) } else { rng.below(100) as f64 / 4.0 }),
        DataType::Utf8 => Value::Utf8(rng.pick(&STRINGS).to_string()),
    }
}

/// A random table of `rows` rows with one column of each type, plus a column of only NULLs and a long-run column.
/// Pass `nan = false` when the test compares values with `==` (NaN is not equal to itself).
pub fn table(rng: &mut Rng, rows: usize, nan: bool) -> Table {
    let types = [DataType::Bool, DataType::Int32, DataType::Int64, DataType::Float64, DataType::Utf8];
    let mut fields = vec![];
    let mut columns = vec![];
    for (i, ty) in types.iter().enumerate() {
        fields.push(Field { name: format!("c{i}"), ty: *ty, nullable: true });
        let null_pct = *rng.pick(&[0, 10, 60]);
        columns.push((0..rows).map(|_| if rng.chance(null_pct) { None } else { Some(value(rng, *ty, nan)) }).collect());
    }
    fields.push(Field { name: "all_null".into(), ty: DataType::Int64, nullable: true });
    columns.push(vec![None; rows]);
    fields.push(Field { name: "runs".into(), ty: DataType::Int32, nullable: false });
    columns.push((0..rows).map(|i| Some(Value::Int32((i / 37) as i32))).collect());
    Table { fields, columns }
}

fn same_value(a: &Option<Value>, b: &Option<Value>) -> bool {
    match (a, b) {
        (Some(Value::Float64(x)), Some(Value::Float64(y))) => x.to_bits() == y.to_bits(), // the same BITS: -0.0 is not 0.0
        _ => a == b,
    }
}

/// Equal columns, comparing floats by bit pattern.
pub fn same_table(a: &Table, b: &Table) -> Result<(), String> {
    if a.fields != b.fields {
        return Err(format!("schemas differ: {:?} vs {:?}", a.fields, b.fields));
    }
    for (f, (x, y)) in a.fields.iter().zip(a.columns.iter().zip(&b.columns)) {
        if x.len() != y.len() {
            return Err(format!("column {}: {} rows vs {}", f.name, x.len(), y.len()));
        }
        if let Some(i) = (0..x.len()).find(|&i| !same_value(&x[i], &y[i])) {
            return Err(format!("column {} row {i}: {:?} vs {:?}", f.name, x[i], y[i]));
        }
    }
    Ok(())
}
