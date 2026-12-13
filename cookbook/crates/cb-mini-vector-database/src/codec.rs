//! The binary codec: a little-endian writer, and a reader that checks every length before it trusts it. The log
//! and the snapshot both use it.

use std::collections::BTreeMap;

use crate::error::{DbError, Result};
use crate::schema::{FieldType, Meta, Metric, Record, Schema, Value};

// ============================================================ binary codec ============================================================
#[derive(Default)]
pub(crate) struct Writer(pub(crate) Vec<u8>);
impl Writer {
    pub(crate) fn u8(&mut self, x: u8) {
        self.0.push(x);
    }
    pub(crate) fn u32(&mut self, x: u32) {
        self.0.extend_from_slice(&x.to_le_bytes());
    }
    pub(crate) fn u64(&mut self, x: u64) {
        self.0.extend_from_slice(&x.to_le_bytes());
    }
    fn f32s(&mut self, v: &[f32]) {
        v.iter().for_each(|x| self.u32(x.to_bits()));
    }
    pub(crate) fn str(&mut self, s: &str) {
        self.u32(s.len() as u32);
        self.0.extend_from_slice(s.as_bytes());
    }
    fn value(&mut self, v: &Value) {
        match v {
            Value::Bool(b) => {
                self.u8(0);
                self.u8(*b as u8);
            }
            Value::Int(i) => {
                self.u8(1);
                self.u64(*i as u64);
            }
            Value::Str(s) => {
                self.u8(2);
                self.str(s);
            }
        }
    }
    pub(crate) fn record(&mut self, r: &Record) {
        self.f32s(&r.vector);
        self.u32(r.meta.len() as u32);
        for (k, v) in &r.meta {
            self.str(k);
            self.value(v);
        }
    }
    pub(crate) fn schema(&mut self, s: &Schema) {
        self.u32(s.dim as u32);
        self.u8(s.metric as u8);
        self.u32(s.fields.len() as u32);
        for (n, t) in &s.fields {
            self.str(n);
            self.u8(*t as u8);
        }
    }
}
/// Every read is bounds checked: input bytes are never trusted, even after the checksum.
pub(crate) struct Reader<'a> {
    pub(crate) b: &'a [u8],
    pub(crate) p: usize,
}
impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8]> {
        let end = self
            .p
            .checked_add(n)
            .filter(|&e| e <= self.b.len())
            .ok_or(DbError::Corrupt("truncated"))?;
        let s = &self.b[self.p..end];
        self.p = end;
        Ok(s)
    }
    pub(crate) fn u8(&mut self) -> Result<u8> {
        Ok(self.take(1)?[0])
    }
    pub(crate) fn u32(&mut self) -> Result<u32> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into().unwrap()))
    }
    pub(crate) fn u64(&mut self) -> Result<u64> {
        Ok(u64::from_le_bytes(self.take(8)?.try_into().unwrap()))
    }
    /// A count of items that each need at least `min_bytes`: rejects absurd counts BEFORE any allocation.
    pub(crate) fn count(&mut self, min_bytes: usize) -> Result<usize> {
        let n = self.u32()? as usize;
        if n.saturating_mul(min_bytes) > self.b.len() - self.p {
            return Err(DbError::Corrupt("count exceeds remaining bytes"));
        }
        Ok(n)
    }
    fn f32s(&mut self, n: usize) -> Result<Vec<f32>> {
        Ok(self
            .take(n * 4)?
            .as_chunks::<4>()
            .0
            .iter()
            .map(|c| f32::from_bits(u32::from_le_bytes(*c)))
            .collect())
    }
    pub(crate) fn str(&mut self) -> Result<String> {
        let n = self.count(1)?;
        String::from_utf8(self.take(n)?.to_vec()).map_err(|_| DbError::Corrupt("invalid utf-8"))
    }
    fn value(&mut self) -> Result<Value> {
        Ok(match self.u8()? {
            0 => Value::Bool(self.u8()? != 0),
            1 => Value::Int(self.u64()? as i64),
            2 => Value::Str(self.str()?),
            _ => return Err(DbError::Corrupt("unknown value tag")),
        })
    }
    pub(crate) fn record(&mut self, dim: usize) -> Result<Record> {
        let vector = self.f32s(dim)?;
        let mut meta = Meta::new();
        for _ in 0..self.count(6)? {
            let k = self.str()?;
            meta.insert(k, self.value()?);
        }
        Ok(Record { vector, meta })
    }
    pub(crate) fn schema(&mut self) -> Result<Schema> {
        let dim = self.u32()? as usize;
        let metric = *[Metric::L2, Metric::Cosine, Metric::Dot]
            .get(self.u8()? as usize)
            .ok_or(DbError::Corrupt("unknown metric"))?;
        let mut fields = BTreeMap::new();
        for _ in 0..self.count(5)? {
            let n = self.str()?;
            fields.insert(
                n,
                *FieldType::ALL
                    .get(self.u8()? as usize)
                    .ok_or(DbError::Corrupt("unknown field type"))?,
            );
        }
        let s = Schema {
            dim,
            metric,
            fields,
        };
        s.validate()
            .map_err(|_| DbError::Corrupt("invalid schema"))?;
        Ok(s)
    }
}
