//! Arrow-style columnar arrays: the in-memory format a Parquet reader hands to a query engine.
//!
//! Parquet is for storage: compressed, encoded, organised for skipping. Arrow is for computation: every column is a few flat,
//! contiguous buffers that a CPU can scan with no decoding. Two ideas make it work.
//!
//! * VALIDITY BITMAP. NULL-ness is one bit per value (1 = valid), kept apart from the values. The value slot of a null holds
//!   anything (here zero), so a sum can run over the raw values and the bitmap is consulted only when nulls exist. If a column has
//!   no nulls the bitmap is absent.
//! * OFFSETS. A string column is two buffers: `offsets` (length + 1 entries of i32) and `data` (all bytes back to back). Value `i`
//!   is `data[offsets[i]..offsets[i + 1]]`. No per-string allocation, no pointers.
//!
//! Buffers are shared (`Arc`), and an array is a view `(buffer, offset, len)`, so SLICING copies nothing. That is the difference
//! between handing a batch to another operator and copying it. The kernels at the bottom (sum, min/max, comparison, filter, take)
//! are written for clarity, not speed; a production kernel processes the bitmap 64 bits at a time and uses SIMD.

use std::sync::Arc;

use crate::types::{DataType, Value};

/// One bit per value, least significant bit first within a byte, as in Arrow.
#[derive(Clone, Debug, PartialEq)]
pub struct Bitmap {
    buf: Arc<Vec<u8>>,
    offset: usize,
    len: usize,
}

impl Bitmap {
    pub fn from_bools(bits: &[bool]) -> Bitmap {
        let mut buf = vec![0u8; bits.len().div_ceil(8)];
        for (i, &b) in bits.iter().enumerate() {
            if b {
                buf[i / 8] |= 1 << (i % 8);
            }
        }
        Bitmap { buf: Arc::new(buf), offset: 0, len: bits.len() }
    }
    pub fn len(&self) -> usize {
        self.len
    }
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }
    pub fn get(&self, i: usize) -> bool {
        assert!(i < self.len);
        let j = self.offset + i;
        self.buf[j / 8] >> (j % 8) & 1 == 1
    }
    pub fn count_set(&self) -> usize {
        (0..self.len).filter(|&i| self.get(i)).count()
    }
    pub fn slice(&self, offset: usize, len: usize) -> Bitmap {
        assert!(offset + len <= self.len);
        Bitmap { buf: self.buf.clone(), offset: self.offset + offset, len }
    }
    pub fn bytes(&self) -> usize {
        self.buf.len()
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct PrimitiveArray<T> {
    values: Arc<Vec<T>>,
    offset: usize,
    len: usize,
    validity: Option<Bitmap>,
}

impl<T: Copy + Default> PrimitiveArray<T> {
    pub fn from_options(v: &[Option<T>]) -> Self {
        let values: Vec<T> = v.iter().map(|x| x.unwrap_or_default()).collect();
        let validity = v.iter().any(Option::is_none).then(|| Bitmap::from_bools(&v.iter().map(Option::is_some).collect::<Vec<_>>()));
        PrimitiveArray { len: values.len(), values: Arc::new(values), offset: 0, validity }
    }
    pub fn len(&self) -> usize {
        self.len
    }
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }
    pub fn is_valid(&self, i: usize) -> bool {
        self.validity.as_ref().is_none_or(|b| b.get(i))
    }
    pub fn get(&self, i: usize) -> Option<T> {
        assert!(i < self.len);
        self.is_valid(i).then(|| self.values[self.offset + i])
    }
    pub fn null_count(&self) -> usize {
        self.validity.as_ref().map_or(0, |b| b.len() - b.count_set())
    }
    /// A view of `len` values from `offset`; shares both buffers.
    pub fn slice(&self, offset: usize, len: usize) -> Self {
        assert!(offset + len <= self.len);
        PrimitiveArray { values: self.values.clone(), offset: self.offset + offset, len, validity: self.validity.as_ref().map(|b| b.slice(offset, len)) }
    }
    /// The raw value buffer for this view, nulls included (their slots hold the default).
    pub fn raw(&self) -> &[T] {
        &self.values[self.offset..self.offset + self.len]
    }
    pub fn shares_buffer_with(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.values, &other.values)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct StringArray {
    offsets: Arc<Vec<i32>>,
    data: Arc<Vec<u8>>,
    offset: usize,
    len: usize,
    validity: Option<Bitmap>,
}

impl StringArray {
    pub fn from_options(v: &[Option<String>]) -> Self {
        let mut offsets = vec![0i32];
        let mut data = Vec::new();
        for s in v {
            if let Some(s) = s {
                data.extend_from_slice(s.as_bytes());
            }
            offsets.push(data.len() as i32);
        }
        let validity = v.iter().any(Option::is_none).then(|| Bitmap::from_bools(&v.iter().map(Option::is_some).collect::<Vec<_>>()));
        StringArray { len: v.len(), offsets: Arc::new(offsets), data: Arc::new(data), offset: 0, validity }
    }
    pub fn len(&self) -> usize {
        self.len
    }
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }
    pub fn get(&self, i: usize) -> Option<&str> {
        assert!(i < self.len);
        if self.validity.as_ref().is_some_and(|b| !b.get(i)) {
            return None;
        }
        let (s, e) = (self.offsets[self.offset + i] as usize, self.offsets[self.offset + i + 1] as usize);
        Some(std::str::from_utf8(&self.data[s..e]).expect("valid utf-8"))
    }
    pub fn null_count(&self) -> usize {
        self.validity.as_ref().map_or(0, |b| b.len() - b.count_set())
    }
    pub fn slice(&self, offset: usize, len: usize) -> Self {
        assert!(offset + len <= self.len);
        StringArray { offsets: self.offsets.clone(), data: self.data.clone(), offset: self.offset + offset, len, validity: self.validity.as_ref().map(|b| b.slice(offset, len)) }
    }
    pub fn offsets(&self) -> &[i32] {
        &self.offsets[self.offset..self.offset + self.len + 1]
    }
    pub fn data_bytes(&self) -> usize {
        self.data.len()
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct BoolArray {
    bits: Bitmap,
    validity: Option<Bitmap>,
}

impl BoolArray {
    pub fn from_options(v: &[Option<bool>]) -> Self {
        let bits = Bitmap::from_bools(&v.iter().map(|x| x.unwrap_or(false)).collect::<Vec<_>>());
        let validity = v.iter().any(Option::is_none).then(|| Bitmap::from_bools(&v.iter().map(Option::is_some).collect::<Vec<_>>()));
        BoolArray { bits, validity }
    }
    pub fn len(&self) -> usize {
        self.bits.len()
    }
    pub fn is_empty(&self) -> bool {
        self.bits.is_empty()
    }
    pub fn get(&self, i: usize) -> Option<bool> {
        self.validity.as_ref().is_none_or(|b| b.get(i)).then(|| self.bits.get(i))
    }
    pub fn null_count(&self) -> usize {
        self.validity.as_ref().map_or(0, |b| b.len() - b.count_set())
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Array {
    Bool(BoolArray),
    Int32(PrimitiveArray<i32>),
    Int64(PrimitiveArray<i64>),
    Float64(PrimitiveArray<f64>),
    Utf8(StringArray),
}

impl Array {
    pub fn from_values(ty: DataType, v: &[Option<Value>]) -> Array {
        macro_rules! col {
            ($variant:ident, $arr:ident, $pat:path) => {
                Array::$variant($arr::from_options(&v.iter().map(|x| x.as_ref().map(|x| match x { $pat(a) => a.clone(), _ => panic!("wrong type") })).collect::<Vec<_>>()))
            };
        }
        match ty {
            DataType::Bool => col!(Bool, BoolArray, Value::Bool),
            DataType::Int32 => col!(Int32, PrimitiveArray, Value::Int32),
            DataType::Int64 => col!(Int64, PrimitiveArray, Value::Int64),
            DataType::Float64 => col!(Float64, PrimitiveArray, Value::Float64),
            DataType::Utf8 => col!(Utf8, StringArray, Value::Utf8),
        }
    }
    pub fn data_type(&self) -> DataType {
        match self {
            Array::Bool(_) => DataType::Bool,
            Array::Int32(_) => DataType::Int32,
            Array::Int64(_) => DataType::Int64,
            Array::Float64(_) => DataType::Float64,
            Array::Utf8(_) => DataType::Utf8,
        }
    }
    pub fn len(&self) -> usize {
        match self {
            Array::Bool(a) => a.len(),
            Array::Int32(a) => a.len(),
            Array::Int64(a) => a.len(),
            Array::Float64(a) => a.len(),
            Array::Utf8(a) => a.len(),
        }
    }
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
    pub fn null_count(&self) -> usize {
        match self {
            Array::Bool(a) => a.null_count(),
            Array::Int32(a) => a.null_count(),
            Array::Int64(a) => a.null_count(),
            Array::Float64(a) => a.null_count(),
            Array::Utf8(a) => a.null_count(),
        }
    }
    pub fn get(&self, i: usize) -> Option<Value> {
        match self {
            Array::Bool(a) => a.get(i).map(Value::Bool),
            Array::Int32(a) => a.get(i).map(Value::Int32),
            Array::Int64(a) => a.get(i).map(Value::Int64),
            Array::Float64(a) => a.get(i).map(Value::Float64),
            Array::Utf8(a) => a.get(i).map(|s| Value::Utf8(s.to_string())),
        }
    }
    pub fn to_values(&self) -> Vec<Option<Value>> {
        (0..self.len()).map(|i| self.get(i)).collect()
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct RecordBatch {
    pub names: Vec<String>,
    pub columns: Vec<Array>,
}

impl RecordBatch {
    pub fn num_rows(&self) -> usize {
        self.columns.first().map_or(0, Array::len)
    }
    pub fn column(&self, name: &str) -> Option<&Array> {
        self.names.iter().position(|n| n == name).map(|i| &self.columns[i])
    }
}

/// Kernels. Each skips nulls the way SQL does: a null never matches and never contributes.
pub mod compute {
    use super::*;

    pub fn sum_i64(a: &PrimitiveArray<i64>) -> Option<i64> {
        if a.null_count() == a.len() {
            return None;
        }
        // No nulls: sum the raw buffer, no per-value check. With nulls: consult the bitmap.
        Some(if a.null_count() == 0 { a.raw().iter().sum() } else { (0..a.len()).filter_map(|i| a.get(i)).sum() })
    }

    pub fn min_max<T: Copy + Default + PartialOrd>(a: &PrimitiveArray<T>) -> Option<(T, T)> {
        let mut it = (0..a.len()).filter_map(|i| a.get(i));
        let first = it.next()?;
        Some(it.fold((first, first), |(lo, hi), v| (if v < lo { v } else { lo }, if v > hi { v } else { hi })))
    }

    /// A selection bitmap: bit `i` is set if the value is non-null and `pred` holds.
    pub fn select<T: Copy + Default>(a: &PrimitiveArray<T>, pred: impl Fn(T) -> bool) -> Bitmap {
        Bitmap::from_bools(&(0..a.len()).map(|i| a.get(i).is_some_and(&pred)).collect::<Vec<_>>())
    }

    pub fn select_str(a: &StringArray, pred: impl Fn(&str) -> bool) -> Bitmap {
        Bitmap::from_bools(&(0..a.len()).map(|i| a.get(i).is_some_and(&pred)).collect::<Vec<_>>())
    }

    pub fn and(a: &Bitmap, b: &Bitmap) -> Bitmap {
        assert_eq!(a.len(), b.len());
        Bitmap::from_bools(&(0..a.len()).map(|i| a.get(i) && b.get(i)).collect::<Vec<_>>())
    }

    /// Keep the rows whose bit is set.
    pub fn filter(a: &Array, mask: &Bitmap) -> Array {
        let keep: Vec<usize> = (0..mask.len()).filter(|&i| mask.get(i)).collect();
        take(a, &keep)
    }

    pub fn take(a: &Array, idx: &[usize]) -> Array {
        let vals: Vec<Option<Value>> = idx.iter().map(|&i| a.get(i)).collect();
        Array::from_values(a.data_type(), &vals)
    }
}

#[cfg(test)]
mod tests {
    use super::compute::*;
    use super::*;

    #[test]
    fn nulls_are_a_bitmap_and_values_stay_dense() {
        let a = PrimitiveArray::from_options(&[Some(5i64), None, Some(7)]);
        assert_eq!(a.raw(), &[5, 0, 7]);
        assert_eq!((a.get(0), a.get(1), a.get(2), a.null_count()), (Some(5), None, Some(7), 1));
        let b = PrimitiveArray::from_options(&[Some(1i64), Some(2)]);
        assert_eq!(b.null_count(), 0);
        assert!(b.validity.is_none(), "no nulls, no bitmap");
    }

    #[test]
    fn slicing_shares_buffers() {
        let a = PrimitiveArray::from_options(&(0..100).map(|i| (i % 7 != 0).then_some(i as i64)).collect::<Vec<_>>());
        let s = a.slice(10, 20);
        assert!(s.shares_buffer_with(&a));
        assert_eq!((0..20).map(|i| s.get(i)).collect::<Vec<_>>(), (10..30).map(|i| a.get(i)).collect::<Vec<_>>());
        let ss = s.slice(5, 5);
        assert_eq!(ss.get(0), a.get(15));
    }

    #[test]
    fn string_arrays_are_offsets_into_one_buffer() {
        let a = StringArray::from_options(&[Some("ab".into()), None, Some("".into()), Some("cde".into())]);
        assert_eq!(a.offsets(), &[0, 2, 2, 2, 5]);
        assert_eq!(a.data_bytes(), 5);
        assert_eq!((a.get(0), a.get(1), a.get(2), a.get(3)), (Some("ab"), None, Some(""), Some("cde")));
        let s = a.slice(2, 2);
        assert_eq!((s.get(0), s.get(1)), (Some(""), Some("cde")));
    }

    #[test]
    fn kernels_skip_nulls() {
        let a = PrimitiveArray::from_options(&[Some(3i64), None, Some(9), Some(-4)]);
        assert_eq!(sum_i64(&a), Some(8));
        assert_eq!(min_max(&a), Some((-4, 9)));
        let m = select(&a, |v| v > 0);
        assert_eq!((0..4).map(|i| m.get(i)).collect::<Vec<_>>(), vec![true, false, true, false], "a null never matches");
        let arr = Array::Int64(a.clone());
        let f = filter(&arr, &m);
        assert_eq!(f.to_values(), vec![Some(Value::Int64(3)), Some(Value::Int64(9))]);
        assert_eq!(sum_i64(&PrimitiveArray::from_options(&[None, None])), None);
    }

    #[test]
    fn bitmaps_pack_lsb_first() {
        let b = Bitmap::from_bools(&[true, false, false, false, false, false, false, false, true]);
        assert_eq!(b.buf[..], [0b0000_0001, 0b0000_0001]);
        assert!(b.slice(1, 8).get(7));
    }
}
