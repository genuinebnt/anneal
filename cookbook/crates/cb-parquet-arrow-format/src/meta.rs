//! Parquet's metadata structures, as Thrift field ids (from `parquet.thrift`), converted to and from plain Rust structs.
//!
//! A file ends with `FileMetaData` (Thrift compact), then its length as a little-endian u32, then the magic `PAR1`. A reader
//! seeks to the end, reads the length, reads that many bytes backwards, and knows the schema, every row group and the exact byte
//! range of every column chunk without touching any data. That one fact is why Parquet suits object storage: a query that needs
//! two columns of a 10 GB file reads the footer and two ranges.
//!
//! ```text
//! FileMetaData { 1 version, 2 schema [SchemaElement], 3 num_rows, 4 row_groups [RowGroup], 6 created_by, 7 column_orders }
//! SchemaElement { 1 type, 3 repetition_type, 4 name, 5 num_children, 6 converted_type }
//! RowGroup { 1 columns [ColumnChunk], 2 total_byte_size, 3 num_rows }
//! ColumnChunk { 2 file_offset, 3 meta_data: ColumnMetaData }
//! ColumnMetaData { 1 type, 2 encodings, 3 path_in_schema, 4 codec, 5 num_values, 6 total_uncompressed_size,
//!                  7 total_compressed_size, 9 data_page_offset, 11 dictionary_page_offset, 12 statistics }
//! Statistics { 3 null_count, 5 max_value, 6 min_value }       (1 and 2 are the older, ambiguous max and min)
//! PageHeader { 1 type, 2 uncompressed_page_size, 3 compressed_page_size, 5 data_page_header, 7 dictionary_page_header }
//! DataPageHeader { 1 num_values, 2 encoding, 3 definition_level_encoding, 4 repetition_level_encoding }
//! DictionaryPageHeader { 1 num_values, 2 encoding }
//! ```

use crate::thrift::{Reader, Tv, Ty, write_struct};
use crate::types::{DataType, Field};

pub const MAGIC: &[u8; 4] = b"PAR1";

pub const ENC_PLAIN: i32 = 0;
pub const ENC_RLE: i32 = 3;
pub const ENC_PLAIN_DICTIONARY: i32 = 2;
pub const ENC_RLE_DICTIONARY: i32 = 8;
pub const PAGE_DATA: i32 = 0;
pub const PAGE_DICTIONARY: i32 = 2;
pub const CODEC_UNCOMPRESSED: i32 = 0;

pub fn physical_type(t: DataType) -> i32 {
    match t {
        DataType::Bool => 0,
        DataType::Int32 => 1,
        DataType::Int64 => 2,
        DataType::Float64 => 5,
        DataType::Utf8 => 6,
    }
}

fn data_type(physical: i32, converted: Option<i64>) -> Result<DataType, String> {
    Ok(match physical {
        0 => DataType::Bool,
        1 => DataType::Int32,
        2 => DataType::Int64,
        5 => DataType::Float64,
        6 => DataType::Utf8, // BYTE_ARRAY: strings (converted type UTF8 = 0) or, here, any byte string
        n => return Err(format!("physical type {n} is not supported (INT96, FLOAT and FIXED_LEN_BYTE_ARRAY are left out)")),
    })
    .inspect(|_| {
        let _ = converted;
    })
}

#[derive(Clone, Debug, PartialEq)]
pub struct Stats {
    pub min: Option<Vec<u8>>,
    pub max: Option<Vec<u8>>,
    pub null_count: Option<i64>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ColumnMeta {
    pub ty: DataType,
    pub name: String,
    pub encodings: Vec<i32>,
    pub codec: i32,
    pub num_values: i64,
    pub total_uncompressed: i64,
    pub total_compressed: i64,
    pub data_page_offset: i64,
    pub dictionary_page_offset: Option<i64>,
    pub stats: Option<Stats>,
}

impl ColumnMeta {
    /// First byte of the chunk: the dictionary page comes before the data pages when there is one.
    pub fn start(&self) -> i64 {
        match self.dictionary_page_offset {
            Some(d) if d > 0 => d.min(self.data_page_offset),
            _ => self.data_page_offset,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct RowGroupMeta {
    pub columns: Vec<ColumnMeta>,
    pub num_rows: i64,
    pub total_byte_size: i64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct FileMeta {
    pub fields: Vec<Field>,
    pub num_rows: i64,
    pub row_groups: Vec<RowGroupMeta>,
    pub created_by: String,
}

fn s(b: &str) -> Tv {
    Tv::Binary(b.as_bytes().to_vec())
}

fn stats_tv(st: &Stats) -> Tv {
    let mut f = Vec::new();
    if let Some(n) = st.null_count {
        f.push((3, Tv::I64(n)));
    }
    if let Some(m) = &st.max {
        f.push((5, Tv::Binary(m.clone())));
    }
    if let Some(m) = &st.min {
        f.push((6, Tv::Binary(m.clone())));
    }
    Tv::Struct(f)
}

pub fn encode_footer(m: &FileMeta) -> Vec<u8> {
    let mut schema = vec![Tv::Struct(vec![(4, s("schema")), (5, Tv::I32(m.fields.len() as i32))])];
    for f in &m.fields {
        let mut e = vec![(1, Tv::I32(physical_type(f.ty))), (3, Tv::I32(if f.nullable { 1 } else { 0 })), (4, s(&f.name))];
        if f.ty == DataType::Utf8 {
            e.push((6, Tv::I32(0))); // converted_type UTF8
        }
        schema.push(Tv::Struct(e));
    }
    let row_groups: Vec<Tv> = m
        .row_groups
        .iter()
        .map(|rg| {
            let cols: Vec<Tv> = rg
                .columns
                .iter()
                .map(|c| {
                    let mut md = vec![
                        (1, Tv::I32(physical_type(c.ty))),
                        (2, Tv::List(Ty::I32, c.encodings.iter().map(|&e| Tv::I32(e)).collect())),
                        (3, Tv::List(Ty::Binary, vec![s(&c.name)])),
                        (4, Tv::I32(c.codec)),
                        (5, Tv::I64(c.num_values)),
                        (6, Tv::I64(c.total_uncompressed)),
                        (7, Tv::I64(c.total_compressed)),
                        (9, Tv::I64(c.data_page_offset)),
                    ];
                    if let Some(d) = c.dictionary_page_offset {
                        md.push((11, Tv::I64(d)));
                    }
                    if let Some(st) = &c.stats {
                        md.push((12, stats_tv(st)));
                    }
                    Tv::Struct(vec![(2, Tv::I64(c.start())), (3, Tv::Struct(md))])
                })
                .collect();
            Tv::Struct(vec![(1, Tv::List(Ty::Struct, cols)), (2, Tv::I64(rg.total_byte_size)), (3, Tv::I64(rg.num_rows))])
        })
        .collect();
    let mut out = Vec::new();
    write_struct(
        &mut out,
        &[
            (1, Tv::I32(1)),
            (2, Tv::List(Ty::Struct, schema)),
            (3, Tv::I64(m.num_rows)),
            (4, Tv::List(Ty::Struct, row_groups)),
            (6, s(&m.created_by)),
            // Without column_orders a reader may not trust min_value and max_value (the older min and max had no stated order).
            // TypeDefinedOrder (union member 1, an empty struct) says: ordered by the column's type, strings by unsigned bytes.
            (7, Tv::List(Ty::Struct, m.fields.iter().map(|_| Tv::Struct(vec![(1, Tv::Struct(vec![]))])).collect())),
        ],
    );
    out
}

fn need<'a>(t: &'a Tv, id: i16, what: &str) -> Result<&'a Tv, String> {
    t.field(id).ok_or_else(|| format!("footer is missing {what} (field {id})"))
}

fn int(t: &Tv, id: i16, what: &str) -> Result<i64, String> {
    need(t, id, what)?.as_i64().ok_or_else(|| format!("{what} is not an integer"))
}

fn text(t: &Tv, id: i16, what: &str) -> Result<String, String> {
    String::from_utf8(need(t, id, what)?.as_bytes().ok_or_else(|| format!("{what} is not a string"))?.to_vec()).map_err(|_| format!("{what} is not utf-8"))
}

pub fn decode_footer(bytes: &[u8]) -> Result<FileMeta, String> {
    let root = Reader::new(bytes).read_struct().map_err(|e| e.to_string())?;
    let elems = need(&root, 2, "the schema")?.as_list().ok_or("schema is not a list")?;
    let mut fields = Vec::new();
    for e in elems.iter().skip(1) {
        let physical = int(e, 1, "a column's type")? as i32;
        let converted = e.field(6).and_then(Tv::as_i64);
        fields.push(Field {
            name: text(e, 4, "a column name")?,
            ty: data_type(physical, converted)?,
            nullable: e.field(3).and_then(Tv::as_i64).unwrap_or(0) == 1,
        });
        if e.field(5).is_some() {
            return Err("nested schemas are not supported".into());
        }
    }
    let mut row_groups = Vec::new();
    for rg in need(&root, 4, "the row groups")?.as_list().ok_or("row_groups is not a list")? {
        let mut columns = Vec::new();
        for (i, c) in need(rg, 1, "a row group's columns")?.as_list().ok_or("columns is not a list")?.iter().enumerate() {
            let md = need(c, 3, "column metadata")?;
            let st = md.field(12).map(|st| Stats {
                min: st.field(6).or_else(|| st.field(2)).and_then(Tv::as_bytes).map(<[u8]>::to_vec),
                max: st.field(5).or_else(|| st.field(1)).and_then(Tv::as_bytes).map(<[u8]>::to_vec),
                null_count: st.field(3).and_then(Tv::as_i64),
            });
            columns.push(ColumnMeta {
                ty: fields.get(i).ok_or("more column chunks than schema fields")?.ty,
                name: fields[i].name.clone(),
                encodings: need(md, 2, "encodings")?.as_list().unwrap_or(&[]).iter().filter_map(Tv::as_i64).map(|e| e as i32).collect(),
                codec: int(md, 4, "codec")? as i32,
                num_values: int(md, 5, "num_values")?,
                total_uncompressed: int(md, 6, "total_uncompressed_size")?,
                total_compressed: int(md, 7, "total_compressed_size")?,
                data_page_offset: int(md, 9, "data_page_offset")?,
                dictionary_page_offset: md.field(11).and_then(Tv::as_i64),
                stats: st,
            });
        }
        let num_rows = int(rg, 3, "num_rows")?;
        // a flat file has one chunk per column, and every chunk holds one value per row; sizes and offsets are never negative
        if columns.len() != fields.len() {
            return Err(format!("a row group has {} column chunks for {} columns", columns.len(), fields.len()));
        }
        for c in &columns {
            if c.num_values != num_rows || c.num_values < 0 || c.total_compressed < 0 || c.data_page_offset < 0 || c.dictionary_page_offset.is_some_and(|d| d < 0) {
                return Err(format!("column {} has impossible sizes or offsets", c.name));
            }
        }
        if num_rows < 0 {
            return Err("a row group has a negative row count".into());
        }
        row_groups.push(RowGroupMeta { columns, num_rows, total_byte_size: rg.field(2).and_then(Tv::as_i64).unwrap_or(0) });
    }
    Ok(FileMeta {
        fields,
        num_rows: int(&root, 3, "num_rows")?,
        row_groups,
        created_by: root.field(6).and_then(Tv::as_bytes).map(|b| String::from_utf8_lossy(b).into_owned()).unwrap_or_default(),
    })
}

#[derive(Clone, Debug, PartialEq)]
pub struct PageHeader {
    pub kind: i32,
    pub uncompressed_size: i32,
    pub compressed_size: i32,
    pub num_values: i32,
    pub encoding: i32,
}

pub fn encode_page_header(h: &PageHeader) -> Vec<u8> {
    let inner = if h.kind == PAGE_DICTIONARY {
        (7, Tv::Struct(vec![(1, Tv::I32(h.num_values)), (2, Tv::I32(h.encoding))]))
    } else {
        (5, Tv::Struct(vec![(1, Tv::I32(h.num_values)), (2, Tv::I32(h.encoding)), (3, Tv::I32(ENC_RLE)), (4, Tv::I32(ENC_RLE))]))
    };
    let mut out = Vec::new();
    write_struct(&mut out, &[(1, Tv::I32(h.kind)), (2, Tv::I32(h.uncompressed_size)), (3, Tv::I32(h.compressed_size)), inner]);
    out
}

/// Parse a page header at the start of `bytes`; returns it and how many bytes it took.
pub fn decode_page_header(bytes: &[u8]) -> Result<(PageHeader, usize), String> {
    let mut r = Reader::new(bytes);
    let t = r.read_struct().map_err(|e| e.to_string())?;
    let kind = int(&t, 1, "page type")? as i32;
    let sub = match kind {
        PAGE_DICTIONARY => need(&t, 7, "the dictionary page header")?,
        PAGE_DATA => need(&t, 5, "the data page header (data page v2 is not supported)")?,
        n => return Err(format!("page type {n} is not supported")),
    };
    let h = PageHeader {
        kind,
        uncompressed_size: int(&t, 2, "uncompressed_page_size")? as i32,
        compressed_size: int(&t, 3, "compressed_page_size")? as i32,
        num_values: int(sub, 1, "num_values")? as i32,
        encoding: int(sub, 2, "encoding")? as i32,
    };
    if h.compressed_size < 0 || h.uncompressed_size < 0 || h.num_values < 0 {
        return Err("a page header has a negative size".into());
    }
    Ok((h, r.pos))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn footer_round_trips() {
        let m = FileMeta {
            fields: vec![Field { name: "id".into(), ty: DataType::Int64, nullable: false }, Field { name: "name".into(), ty: DataType::Utf8, nullable: true }],
            num_rows: 3,
            row_groups: vec![RowGroupMeta {
                num_rows: 3,
                total_byte_size: 99,
                columns: vec![
                    ColumnMeta {
                        ty: DataType::Int64,
                        name: "id".into(),
                        encodings: vec![ENC_PLAIN, ENC_RLE],
                        codec: 0,
                        num_values: 3,
                        total_uncompressed: 40,
                        total_compressed: 40,
                        data_page_offset: 4,
                        dictionary_page_offset: None,
                        stats: Some(Stats { min: Some(vec![1; 8]), max: Some(vec![9; 8]), null_count: Some(0) }),
                    },
                    ColumnMeta {
                        ty: DataType::Utf8,
                        name: "name".into(),
                        encodings: vec![ENC_PLAIN, ENC_RLE, ENC_RLE_DICTIONARY],
                        codec: 0,
                        num_values: 3,
                        total_uncompressed: 59,
                        total_compressed: 59,
                        data_page_offset: 80,
                        dictionary_page_offset: Some(44),
                        stats: None,
                    },
                ],
            }],
            created_by: "test".into(),
        };
        assert_eq!(decode_footer(&encode_footer(&m)).unwrap(), m);
    }

    #[test]
    fn page_headers_round_trip_and_report_their_length() {
        for kind in [PAGE_DATA, PAGE_DICTIONARY] {
            let h = PageHeader { kind, uncompressed_size: 1234, compressed_size: 1234, num_values: 77, encoding: ENC_RLE_DICTIONARY };
            let mut bytes = encode_page_header(&h);
            let n = bytes.len();
            bytes.extend_from_slice(b"payload");
            assert_eq!(decode_page_header(&bytes).unwrap(), (h, n));
        }
    }
}
