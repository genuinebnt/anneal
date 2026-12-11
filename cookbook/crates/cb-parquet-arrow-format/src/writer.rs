//! The writer: a `Table` to the bytes of a Parquet file.
//!
//! ```text
//! PAR1
//! row group 0
//!   column chunk "id":    [dictionary page] data page, data page, ...
//!   column chunk "name":  [dictionary page] data page, ...
//! row group 1 ...
//! FileMetaData (Thrift compact)   length (u32 LE)   PAR1
//! ```
//!
//! ROW GROUPS cut the table horizontally (the unit of skipping and of parallelism); within one, each column is stored contiguously
//! as a COLUMN CHUNK (the unit of projection: a query that does not need a column never reads its chunk); a chunk is cut into PAGES
//! (the unit of encoding and, with a page index, of finer skipping). A page holds, in order, the DEFINITION LEVELS (for a nullable
//! column: one small integer per row, 1 = present, 0 = NULL, RLE-encoded; only non-null values are then stored) and the VALUES,
//! either PLAIN or as indices into the chunk's DICTIONARY PAGE.
//!
//! Dictionary encoding applies when a column repeats values: `Auto` chooses it when distinct values are at most half of the non-null
//! values. The dictionary page stores each distinct value once in first-seen order and the data pages store small integer indices,
//! which the RLE/bit-packing hybrid then squeezes further. Statistics (min, max, null count) are computed per chunk.

use std::collections::HashMap;

use crate::meta::*;
use crate::rle;
use crate::types::{DataType, Table, Value};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum DictPolicy {
    Never,
    Auto,
    Always,
}

#[derive(Clone, Debug)]
pub struct WriteOptions {
    pub row_group_rows: usize,
    pub page_rows: usize,
    pub dictionary: DictPolicy,
}

impl Default for WriteOptions {
    fn default() -> Self {
        WriteOptions { row_group_rows: 1000, page_rows: 250, dictionary: DictPolicy::Auto }
    }
}

fn plain(ty: DataType, vals: &[&Value]) -> Vec<u8> {
    let mut out = Vec::new();
    if ty == DataType::Bool {
        let mut bytes = vec![0u8; vals.len().div_ceil(8)];
        for (i, v) in vals.iter().enumerate() {
            if matches!(v, Value::Bool(true)) {
                bytes[i / 8] |= 1 << (i % 8);
            }
        }
        return bytes;
    }
    for v in vals {
        match v {
            Value::Utf8(s) => {
                out.extend_from_slice(&(s.len() as u32).to_le_bytes());
                out.extend_from_slice(s.as_bytes());
            }
            other => out.extend_from_slice(&other.plain()),
        }
    }
    out
}

fn key(v: &Value) -> Vec<u8> {
    v.plain()
}

fn write_page(out: &mut Vec<u8>, kind: i32, num_values: usize, encoding: i32, payload: &[u8]) {
    let h = PageHeader { kind, uncompressed_size: payload.len() as i32, compressed_size: payload.len() as i32, num_values: num_values as i32, encoding };
    out.extend_from_slice(&encode_page_header(&h));
    out.extend_from_slice(payload);
}

fn column_stats(ty: DataType, vals: &[Option<Value>]) -> Stats {
    let nulls = vals.iter().filter(|v| v.is_none()).count() as i64;
    let present: Vec<&Value> = vals.iter().flatten().collect();
    // A NaN makes min and max meaningless for comparisons; real writers omit them too.
    let has_nan = present.iter().any(|v| matches!(v, Value::Float64(f) if f.is_nan()));
    let (mut lo, mut hi) = (None::<&Value>, None::<&Value>);
    if !has_nan && ty != DataType::Bool {
        for v in &present {
            if lo.is_none_or(|l| v.compare(l).is_some_and(|o| o.is_lt())) {
                lo = Some(v);
            }
            if hi.is_none_or(|h| v.compare(h).is_some_and(|o| o.is_gt())) {
                hi = Some(v);
            }
        }
    }
    Stats { min: lo.map(|v| v.plain()), max: hi.map(|v| v.plain()), null_count: Some(nulls) }
}

pub fn write_table(t: &Table, o: &WriteOptions) -> Result<Vec<u8>, String> {
    t.validate()?;
    assert!(o.row_group_rows > 0 && o.page_rows > 0);
    let mut out = MAGIC.to_vec();
    let mut row_groups = Vec::new();
    let n = t.num_rows();
    let mut start = 0;
    while start < n {
        let end = (start + o.row_group_rows).min(n);
        let rg_start = out.len();
        let mut columns = Vec::new();
        for (field, col) in t.fields.iter().zip(&t.columns) {
            let rows = &col[start..end];
            let present: Vec<&Value> = rows.iter().flatten().collect();
            let mut distinct: HashMap<Vec<u8>, u32> = HashMap::new();
            let mut dict: Vec<&Value> = Vec::new();
            for v in &present {
                distinct.entry(key(v)).or_insert_with(|| {
                    dict.push(v);
                    dict.len() as u32 - 1
                });
            }
            let use_dict = field.ty != DataType::Bool
                && match o.dictionary {
                    DictPolicy::Never => false,
                    DictPolicy::Always => !present.is_empty(),
                    DictPolicy::Auto => !present.is_empty() && dict.len() * 2 <= present.len(),
                };
            let chunk_start = out.len();
            let mut dictionary_page_offset = None;
            if use_dict {
                dictionary_page_offset = Some(out.len() as i64);
                write_page(&mut out, PAGE_DICTIONARY, dict.len(), ENC_PLAIN, &plain(field.ty, &dict));
            }
            let data_page_offset = out.len() as i64;
            let width = rle::bit_width((dict.len().max(2) - 1) as u32);
            let mut page_start = 0;
            while page_start < rows.len() {
                let page_end = (page_start + o.page_rows).min(rows.len());
                let page = &rows[page_start..page_end];
                let mut payload = Vec::new();
                if field.nullable {
                    let levels: Vec<u32> = page.iter().map(|v| v.is_some() as u32).collect();
                    let enc = rle::encode(&levels, 1);
                    payload.extend_from_slice(&(enc.len() as u32).to_le_bytes());
                    payload.extend_from_slice(&enc);
                }
                let vals: Vec<&Value> = page.iter().flatten().collect();
                if use_dict {
                    let idx: Vec<u32> = vals.iter().map(|v| distinct[&key(v)]).collect();
                    payload.push(width);
                    payload.extend_from_slice(&rle::encode(&idx, width));
                    write_page(&mut out, PAGE_DATA, page.len(), ENC_RLE_DICTIONARY, &payload);
                } else {
                    payload.extend_from_slice(&plain(field.ty, &vals));
                    write_page(&mut out, PAGE_DATA, page.len(), ENC_PLAIN, &payload);
                }
                page_start = page_end;
            }
            let size = (out.len() - chunk_start) as i64;
            let mut encodings = vec![ENC_PLAIN, ENC_RLE];
            if use_dict {
                encodings.push(ENC_RLE_DICTIONARY);
            }
            columns.push(ColumnMeta {
                ty: field.ty,
                name: field.name.clone(),
                encodings,
                codec: CODEC_UNCOMPRESSED,
                num_values: rows.len() as i64,
                total_uncompressed: size,
                total_compressed: size,
                data_page_offset,
                dictionary_page_offset,
                stats: Some(column_stats(field.ty, rows)),
            });
        }
        row_groups.push(RowGroupMeta { columns, num_rows: (end - start) as i64, total_byte_size: (out.len() - rg_start) as i64 });
        start = end;
    }
    let footer = encode_footer(&FileMeta { fields: t.fields.clone(), num_rows: n as i64, row_groups, created_by: "anneal cookbook parquet_arrow_format".into() });
    out.extend_from_slice(&footer);
    out.extend_from_slice(&(footer.len() as u32).to_le_bytes());
    out.extend_from_slice(MAGIC);
    Ok(out)
}
