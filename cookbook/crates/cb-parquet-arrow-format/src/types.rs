//! The data model shared by the writer, the reader and the Arrow arrays: types, values, and a row-oriented `Table` to write from.

use std::cmp::Ordering;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DataType {
    Bool,
    Int32,
    Int64,
    Float64,
    Utf8,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Bool(bool),
    Int32(i32),
    Int64(i64),
    Float64(f64),
    Utf8(String),
}

impl Value {
    pub fn data_type(&self) -> DataType {
        match self {
            Value::Bool(_) => DataType::Bool,
            Value::Int32(_) => DataType::Int32,
            Value::Int64(_) => DataType::Int64,
            Value::Float64(_) => DataType::Float64,
            Value::Utf8(_) => DataType::Utf8,
        }
    }

    /// Order two values of the same type. Strings compare by bytes, as Parquet statistics do. NaN has no order.
    pub fn compare(&self, other: &Value) -> Option<Ordering> {
        match (self, other) {
            (Value::Bool(a), Value::Bool(b)) => Some(a.cmp(b)),
            (Value::Int32(a), Value::Int32(b)) => Some(a.cmp(b)),
            (Value::Int64(a), Value::Int64(b)) => Some(a.cmp(b)),
            (Value::Float64(a), Value::Float64(b)) => a.partial_cmp(b),
            (Value::Utf8(a), Value::Utf8(b)) => Some(a.as_bytes().cmp(b.as_bytes())),
            _ => None,
        }
    }

    /// Parquet's PLAIN encoding of a single value (used for statistics too).
    pub fn plain(&self) -> Vec<u8> {
        match self {
            Value::Bool(b) => vec![*b as u8],
            Value::Int32(v) => v.to_le_bytes().to_vec(),
            Value::Int64(v) => v.to_le_bytes().to_vec(),
            Value::Float64(v) => v.to_le_bytes().to_vec(),
            Value::Utf8(s) => s.as_bytes().to_vec(),
        }
    }

    pub fn from_plain(ty: DataType, b: &[u8]) -> Option<Value> {
        Some(match ty {
            DataType::Bool => Value::Bool(*b.first()? != 0),
            DataType::Int32 => Value::Int32(i32::from_le_bytes(b.try_into().ok()?)),
            DataType::Int64 => Value::Int64(i64::from_le_bytes(b.try_into().ok()?)),
            DataType::Float64 => Value::Float64(f64::from_le_bytes(b.try_into().ok()?)),
            DataType::Utf8 => Value::Utf8(String::from_utf8(b.to_vec()).ok()?),
        })
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Field {
    pub name: String,
    pub ty: DataType,
    pub nullable: bool,
}

/// A table to write: one `Vec<Option<Value>>` per column, all the same length. `None` is NULL.
#[derive(Clone, Debug, PartialEq)]
pub struct Table {
    pub fields: Vec<Field>,
    pub columns: Vec<Vec<Option<Value>>>,
}

impl Table {
    pub fn num_rows(&self) -> usize {
        self.columns.first().map_or(0, Vec::len)
    }

    pub fn validate(&self) -> Result<(), String> {
        if self.fields.len() != self.columns.len() {
            return Err("fields and columns differ in number".into());
        }
        for (f, c) in self.fields.iter().zip(&self.columns) {
            if c.len() != self.num_rows() {
                return Err(format!("column {} has {} rows, expected {}", f.name, c.len(), self.num_rows()));
            }
            for v in c {
                match v {
                    None if !f.nullable => return Err(format!("column {} is not nullable but holds a NULL", f.name)),
                    Some(v) if v.data_type() != f.ty => return Err(format!("column {} holds a {:?}", f.name, v.data_type())),
                    _ => {}
                }
            }
        }
        Ok(())
    }
}

/// A deterministic sample table, mirrored line by line in `tests/interop/make_fixtures.py`, so a file written by pyarrow can be
/// compared with it and a file written here can be checked by pyarrow against the same rule.
pub fn sample_table(n: usize) -> Table {
    const NAMES: [&str; 5] = ["alpha", "beta", "gamma", "delta", "epsilon"];
    const CITIES: [&str; 4] = ["Oslo", "Lima", "Pune", "Kyiv"];
    let fields = vec![
        Field { name: "id".into(), ty: DataType::Int64, nullable: false },
        Field { name: "name".into(), ty: DataType::Utf8, nullable: true },
        Field { name: "score".into(), ty: DataType::Float64, nullable: true },
        Field { name: "flag".into(), ty: DataType::Bool, nullable: false },
        Field { name: "qty".into(), ty: DataType::Int32, nullable: true },
        Field { name: "city".into(), ty: DataType::Utf8, nullable: false },
    ];
    let col = |f: &dyn Fn(usize) -> Option<Value>| (0..n).map(f).collect::<Vec<_>>();
    Table {
        fields,
        columns: vec![
            col(&|i| Some(Value::Int64(i as i64))),
            col(&|i| (i % 7 != 3).then(|| Value::Utf8(NAMES[i % 5].to_string()))),
            col(&|i| (i % 11 != 5).then_some(Value::Float64(i as f64 * 0.25))),
            col(&|i| Some(Value::Bool(i % 3 == 0))),
            col(&|i| (i % 13 != 7).then_some(Value::Int32((i % 50) as i32))),
            col(&|i| Some(Value::Utf8(CITIES[i % 4].to_string()))),
        ],
    }
}
