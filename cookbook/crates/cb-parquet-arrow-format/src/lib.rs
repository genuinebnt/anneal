//! RECIPE 4103 (database): the Parquet file format from the bytes up, plus Arrow-style columnar arrays: row groups, pages, dictionary and RLE encodings, statistics, pushdown.
//! LEVEL: advanced
//! Use in: understanding what DuckDB, Spark, Snowflake, Trino, Photon and every data lake read and write; the "why is columnar fast" and "how does predicate pushdown work" interviews.   Run: cargo run --release -p cb-parquet-arrow-format
//!
//! WHAT: an analytical query touches few columns of many rows. A row store reads whole rows to get them; a COLUMN store keeps each
//! column's values together, so the query reads only the columns it names, and each column compresses far better because its values
//! look alike. Parquet is the standard on-disk format for that (Dremel's lineage, see `dremel_nested_columnar_shredding` for nested
//! data); Arrow is the standard in-memory one. This recipe writes and reads real Parquet files, and they interoperate: files this
//! writer produces are read by pyarrow, and files pyarrow produced (checked in under `tests/fixtures`) are read by this reader.
//! * `thrift.rs`: the Thrift compact protocol that encodes all metadata (field headers, zigzag varints, lists).
//! * `rle.rs`: the RLE / bit-packing hybrid for definition levels and dictionary indices.
//! * `meta.rs`: the footer and page header structures, by Thrift field id.
//! * `writer.rs`: row groups, column chunks, pages, dictionary encoding, statistics.
//! * `reader.rs`: footer-first reads, projection, statistics and dictionary pruning, late materialisation, and counters that prove
//!   the I/O was avoided.
//! * `arrow.rs`: validity bitmaps, offsets for strings, zero-copy slices and a few compute kernels, the shape of a decoded batch.
//!
//! Supported: flat schemas of BOOLEAN, INT32, INT64, DOUBLE and UTF-8 strings, required or optional, uncompressed, data page v1,
//! PLAIN and RLE_DICTIONARY. Left out and said so in the README: nested types, compression codecs, data page v2, page indexes, bloom
//! filters, DELTA encodings, INT96, decimals and timestamps.
//!
//! COMMON USES: data lakes (S3 + Parquet), Delta Lake/Iceberg/Hudi table files, Spark and DuckDB scans, Snowflake and BigQuery
//! external tables, ML feature stores, every "export to Parquet" button.
//! Read: https://parquet.apache.org/docs/file-format/ (the format), https://github.com/apache/parquet-format/blob/master/src/main/thrift/parquet.thrift
//! (the field ids used here), https://arrow.apache.org/docs/format/Columnar.html (the Arrow layout), and the Dremel paper
//! (https://research.google/pubs/dremel-interactive-analysis-of-web-scale-datasets-2/)

// Reading order: thrift, rle, types, meta, writer, reader, arrow.
pub mod arrow; // validity bitmaps, offsets, kernels
pub mod meta; // footer and page headers by field id
pub mod reader; // scan with pushdown
pub mod rle; // RLE / bit-packing hybrid
pub mod thrift; // compact protocol
pub mod types; // data types, values, Table
pub mod writer; // table to bytes

pub use arrow::{Array, RecordBatch};
pub use reader::{Op, ParquetFile, Predicate, ScanStats};
pub use types::{DataType, Field, Table, Value};
pub use writer::{DictPolicy, WriteOptions, write_table};
