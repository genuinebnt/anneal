//! The reader: footer first, then only the bytes a query needs.
//!
//! `ParquetFile::open` reads the last eight bytes (footer length and magic), then the footer, and nothing else. `scan` then plans:
//!
//! 1. PRUNE ROW GROUPS BY STATISTICS. Each chunk's min and max say whether a predicate can possibly match; a row group whose
//!    chunk for the predicate column lies entirely outside the range is skipped without reading one data byte. Data that is
//!    sorted or clustered by the filter column (timestamps, ids) makes this very effective; random data defeats it.
//! 2. PRUNE BY DICTIONARY. For an equality predicate on a dictionary-encoded chunk, read only the small dictionary page; if the
//!    value is not in it, skip the chunk's data pages. Statistics cannot say that a value inside [min, max] is absent; the
//!    dictionary can.
//! 3. FILTER COLUMNS FIRST, THEN PROJECT. Read and decode the predicate columns, compute which rows survive, and only if some do,
//!    read the other requested columns (LATE MATERIALISATION at row-group granularity). Pages are not skipped inside a chunk;
//!    that needs the optional page index (column index and offset index), which this recipe does not write.
//!
//! `ScanStats` counts what happened, so a test can assert that a pushdown really avoided I/O instead of only returning the right
//! rows. Bytes are counted per column-chunk range fetched, which is what an object-store reader would pay for.

use std::cmp::Ordering;
use std::collections::HashMap;

use crate::arrow::{Array, RecordBatch};
use crate::meta::*;
use crate::rle;
use crate::types::{DataType, Field, Value};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Op {
    Eq,
    Lt,
    Le,
    Gt,
    Ge,
}

#[derive(Clone, Debug)]
pub struct Predicate {
    pub column: String,
    pub op: Op,
    pub value: Value,
}

impl Predicate {
    pub fn new(column: &str, op: Op, value: Value) -> Self {
        Predicate { column: column.into(), op, value }
    }
    fn matches(&self, v: &Value) -> bool {
        match v.compare(&self.value) {
            None => false,
            Some(o) => match self.op {
                Op::Eq => o == Ordering::Equal,
                Op::Lt => o == Ordering::Less,
                Op::Le => o != Ordering::Greater,
                Op::Gt => o == Ordering::Greater,
                Op::Ge => o != Ordering::Less,
            },
        }
    }
    /// Could any value in `[min, max]` satisfy this? True when unsure.
    fn may_match(&self, min: &Value, max: &Value) -> bool {
        let (Some(lo), Some(hi)) = (self.value.compare(min), self.value.compare(max)) else {
            return true;
        };
        match self.op {
            Op::Eq => lo != Ordering::Less && hi != Ordering::Greater,
            Op::Lt => lo == Ordering::Greater,
            Op::Le => lo != Ordering::Less,
            Op::Gt => hi == Ordering::Less,
            Op::Ge => hi != Ordering::Greater,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ScanStats {
    pub row_groups: usize,
    pub skipped_by_statistics: usize,
    pub skipped_by_dictionary: usize,
    pub skipped_after_filtering: usize,
    pub chunks_read: usize,
    pub bytes_read: usize,
    pub rows_decoded: usize,
    pub rows_returned: usize,
}

pub struct ParquetFile<'a> {
    bytes: &'a [u8],
    pub meta: FileMeta,
}

/// No page may claim more values than this. Run-length data can say "a billion zeros" in a few bytes, so a count taken from
/// the file is a memory request the reader must refuse before honouring it.
const MAX_PAGE_VALUES: usize = 1 << 24;

fn plain_values(ty: DataType, mut b: &[u8], count: usize) -> Result<Vec<Value>, String> {
    let mut out = Vec::with_capacity(count.min(MAX_PAGE_VALUES.min(1 << 16)));
    if ty == DataType::Bool {
        for i in 0..count {
            out.push(Value::Bool(*b.get(i / 8).ok_or("boolean page ends early")? >> (i % 8) & 1 == 1));
        }
        return Ok(out);
    }
    for _ in 0..count {
        let width = match ty {
            DataType::Int32 => 4,
            DataType::Int64 | DataType::Float64 => 8,
            DataType::Utf8 => {
                let n = u32::from_le_bytes(b.get(..4).ok_or("string page ends early")?.try_into().unwrap()) as usize;
                b = &b[4..];
                n
            }
            DataType::Bool => unreachable!(),
        };
        let raw = b.get(..width).ok_or("value page ends early")?;
        out.push(Value::from_plain(ty, raw).ok_or("value is not valid for its type")?);
        b = &b[width..];
    }
    Ok(out)
}

impl<'a> ParquetFile<'a> {
    pub fn open(bytes: &'a [u8]) -> Result<Self, String> {
        if bytes.len() < 12 || &bytes[..4] != MAGIC || &bytes[bytes.len() - 4..] != MAGIC {
            return Err("not a Parquet file (missing PAR1 magic)".into());
        }
        let n = u32::from_le_bytes(bytes[bytes.len() - 8..bytes.len() - 4].try_into().unwrap()) as usize;
        let end = bytes.len() - 8;
        let start = end.checked_sub(n).filter(|&s| s >= 4).ok_or("footer length is larger than the file")?;
        Ok(ParquetFile { bytes, meta: decode_footer(&bytes[start..end])? })
    }

    pub fn schema(&self) -> &[Field] {
        &self.meta.fields
    }

    fn chunk_bytes(&self, c: &ColumnMeta) -> Result<&'a [u8], String> {
        let (s, len) = (usize::try_from(c.start()).unwrap_or(usize::MAX), usize::try_from(c.total_compressed).unwrap_or(usize::MAX));
        self.bytes.get(s..s.checked_add(len).unwrap_or(usize::MAX)).ok_or_else(|| format!("column chunk {} lies outside the file", c.name))
    }

    /// Decode one column chunk into one value per row. `dictionary_only` stops after the dictionary page.
    fn decode_chunk(&self, c: &ColumnMeta, nullable: bool, dictionary_only: bool) -> Result<ChunkOut, String> {
        if c.codec != CODEC_UNCOMPRESSED {
            return Err(format!("compression codec {} is not supported (write with compression 'none')", c.codec));
        }
        let mut buf = self.chunk_bytes(c)?;
        let (mut dict, mut values): (Option<Vec<Value>>, Vec<Option<Value>>) = (None, Vec::new());
        while !buf.is_empty() && values.len() < c.num_values as usize {
            let (h, used) = decode_page_header(buf)?;
            let end = used.checked_add(h.compressed_size as usize).ok_or("page size overflows")?;
            if h.num_values as usize > MAX_PAGE_VALUES {
                return Err(format!("a page claims {} values", h.num_values));
            }
            let payload = buf.get(used..end).ok_or("page payload ends early")?;
            buf = &buf[end..];
            if h.kind == PAGE_DICTIONARY {
                dict = Some(plain_values(c.ty, payload, h.num_values as usize)?);
                if dictionary_only {
                    return Ok(ChunkOut::Dictionary(dict.unwrap(), end));
                }
                continue;
            }
            let rows = h.num_values as usize;
            let (levels, mut body) = if nullable {
                let n = u32::from_le_bytes(payload.get(..4).ok_or("definition levels end early")?.try_into().unwrap()) as usize;
                let end = n.checked_add(4).ok_or("definition levels end early")?;
                let enc = payload.get(4..end).ok_or("definition levels end early")?;
                (rle::decode(enc, 1, rows)?, &payload[end..])
            } else {
                (vec![1; rows], payload)
            };
            let present = levels.iter().filter(|&&l| l == 1).count();
            let decoded: Vec<Value> = match h.encoding {
                ENC_PLAIN => plain_values(c.ty, body, present)?,
                ENC_RLE_DICTIONARY | ENC_PLAIN_DICTIONARY => {
                    let d = dict.as_ref().ok_or("dictionary-encoded page without a dictionary page")?;
                    let width = *body.first().ok_or("dictionary indices end early")?;
                    body = &body[1..];
                    rle::decode(body, width, present)?
                        .into_iter()
                        .map(|i| d.get(i as usize).cloned().ok_or_else(|| "dictionary index out of range".to_string()))
                        .collect::<Result<_, _>>()?
                }
                e => return Err(format!("page encoding {e} is not supported")),
            };
            let mut it = decoded.into_iter();
            values.extend(levels.iter().map(|&l| if l == 1 { it.next() } else { None }));
        }
        if dictionary_only {
            return Ok(ChunkOut::NoDictionary);
        }
        if values.len() != c.num_values as usize {
            return Err(format!("column {} decoded {} values, metadata says {}", c.name, values.len(), c.num_values));
        }
        Ok(ChunkOut::Values(values))
    }

    /// Read `columns` (all if empty) of the rows matching every predicate.
    pub fn scan(&self, columns: &[&str], predicates: &[Predicate]) -> Result<(RecordBatch, ScanStats), String> {
        let schema = self.schema();
        let idx = |name: &str| schema.iter().position(|f| f.name == name).ok_or_else(|| format!("no column named {name}"));
        let wanted: Vec<usize> = if columns.is_empty() { (0..schema.len()).collect() } else { columns.iter().map(|c| idx(c)).collect::<Result<_, _>>()? };
        let pred_cols: Vec<(usize, &Predicate)> = predicates.iter().map(|p| Ok((idx(&p.column)?, p))).collect::<Result<_, String>>()?;
        let mut stats = ScanStats { row_groups: self.meta.row_groups.len(), ..Default::default() };
        let mut out: Vec<Vec<Option<Value>>> = vec![Vec::new(); wanted.len()];
        'groups: for rg in &self.meta.row_groups {
            // 1. statistics
            for (ci, p) in &pred_cols {
                if let Some(Stats { min: Some(lo), max: Some(hi), .. }) = &rg.columns[*ci].stats {
                    let ty = rg.columns[*ci].ty;
                    if let (Some(lo), Some(hi)) = (Value::from_plain(ty, lo), Value::from_plain(ty, hi))
                        && !p.may_match(&lo, &hi)
                    {
                        stats.skipped_by_statistics += 1;
                        continue 'groups;
                    }
                }
                if rg.columns[*ci].stats.as_ref().is_some_and(|s| s.null_count == Some(rg.num_rows)) {
                    stats.skipped_by_statistics += 1; // an all-NULL column matches no predicate
                    continue 'groups;
                }
            }
            // 2. dictionary
            let mut dict_bytes: HashMap<usize, usize> = HashMap::new();
            for (ci, p) in &pred_cols {
                let c = &rg.columns[*ci];
                if p.op == Op::Eq
                    && c.encodings.contains(&ENC_RLE_DICTIONARY)
                    && let ChunkOut::Dictionary(d, bytes) = self.decode_chunk(c, schema[*ci].nullable, true)?
                {
                    // The dictionary page is a prefix of the chunk, so a ranged read fetches just that much.
                    stats.bytes_read += bytes;
                    dict_bytes.insert(*ci, bytes);
                    if !d.iter().any(|v| p.matches(v)) {
                        stats.skipped_by_dictionary += 1;
                        continue 'groups;
                    }
                }
            }
            // 3. predicate columns first
            let mut needed: Vec<usize> = pred_cols.iter().map(|(c, _)| *c).collect();
            needed.sort();
            needed.dedup();
            let mut decoded: Vec<Option<Vec<Option<Value>>>> = vec![None; schema.len()];
            let fetch = |ci: usize, stats: &mut ScanStats, decoded: &mut Vec<Option<Vec<Option<Value>>>>| -> Result<(), String> {
                if decoded[ci].is_none() {
                    let c = &rg.columns[ci];
                    stats.chunks_read += 1;
                    // A dictionary page already fetched for pruning is not paid for twice.
                    stats.bytes_read += (c.total_compressed as usize).saturating_sub(dict_bytes.get(&ci).copied().unwrap_or(0));
                    stats.rows_decoded += c.num_values as usize;
                    match self.decode_chunk(c, schema[ci].nullable, false)? {
                        ChunkOut::Values(v) => decoded[ci] = Some(v),
                        _ => unreachable!(),
                    }
                }
                Ok(())
            };
            for &ci in &needed {
                fetch(ci, &mut stats, &mut decoded)?;
            }
            let rows = rg.num_rows as usize;
            let keep: Vec<usize> = (0..rows)
                .filter(|&r| pred_cols.iter().all(|(ci, p)| decoded[*ci].as_ref().unwrap()[r].as_ref().is_some_and(|v| p.matches(v))))
                .collect();
            if keep.is_empty() && !pred_cols.is_empty() {
                stats.skipped_after_filtering += 1;
                continue;
            }
            for &ci in &wanted {
                fetch(ci, &mut stats, &mut decoded)?;
            }
            for (o, &ci) in out.iter_mut().zip(&wanted) {
                let col = decoded[ci].as_ref().unwrap();
                o.extend(keep.iter().map(|&r| col[r].clone()));
            }
            stats.rows_returned += keep.len();
        }
        let batch = RecordBatch {
            names: wanted.iter().map(|&i| schema[i].name.clone()).collect(),
            columns: wanted.iter().zip(&out).map(|(&i, v)| Array::from_values(schema[i].ty, v)).collect(),
        };
        Ok((batch, stats))
    }
}

enum ChunkOut {
    Values(Vec<Option<Value>>),
    /// The dictionary and how many bytes (header plus payload) the dictionary page took.
    Dictionary(Vec<Value>, usize),
    NoDictionary,
}
