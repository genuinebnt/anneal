//! Interoperability with pyarrow, in both directions. The fixtures were written by pyarrow 26 (`tests/interop/make_fixtures.py`)
//! and are checked in, so the first test needs nothing installed. The second needs Python with pyarrow (set `PYARROW_PYTHON` to
//! pick the interpreter) and is skipped, loudly, without it.

use std::path::Path;
use std::process::Command;

use parquet_arrow_format::types::sample_table;
use parquet_arrow_format::{DictPolicy, ParquetFile, WriteOptions, write_table};

fn read_fixture(name: &str) {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures").join(name);
    let bytes = std::fs::read(&path).unwrap();
    let f = ParquetFile::open(&bytes).unwrap_or_else(|e| panic!("{name}: {e}"));
    assert_eq!(f.meta.num_rows, 300);
    assert_eq!(f.meta.row_groups.len(), 3);
    let (batch, stats) = f.scan(&[], &[]).unwrap();
    assert_eq!(stats.rows_returned, 300);
    let want = sample_table(300);
    for (i, field) in want.fields.iter().enumerate() {
        assert_eq!(batch.names[i], field.name);
        assert_eq!(batch.columns[i].to_values(), want.columns[i], "{name}: column {}", field.name);
    }
}

#[test]
fn files_written_by_pyarrow_with_dictionaries_are_read_correctly() {
    read_fixture("pyarrow_dict.parquet");
    let bytes = std::fs::read(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/pyarrow_dict.parquet")).unwrap();
    let f = ParquetFile::open(&bytes).unwrap();
    assert!(f.meta.row_groups[0].columns.iter().any(|c| c.encodings.contains(&parquet_arrow_format::meta::ENC_RLE_DICTIONARY)), "pyarrow used dictionaries");
}

#[test]
fn files_written_by_pyarrow_with_plain_encoding_are_read_correctly() {
    read_fixture("pyarrow_plain.parquet");
}

#[test]
fn pyarrow_reads_what_this_writer_wrote() {
    let python = std::env::var("PYARROW_PYTHON").unwrap_or_else(|_| "python3".into());
    let have = Command::new(&python).args(["-c", "import pyarrow"]).output().is_ok_and(|o| o.status.success());
    if !have {
        eprintln!("SKIPPED: {python} cannot import pyarrow (set PYARROW_PYTHON to an interpreter that can)");
        return;
    }
    let dir = std::env::temp_dir().join(format!("anneal_parquet_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let verify = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/interop/verify.py");
    for (n, dictionary) in [(1usize, DictPolicy::Auto), (300, DictPolicy::Auto), (300, DictPolicy::Never), (2500, DictPolicy::Always)] {
        let bytes = write_table(&sample_table(n), &WriteOptions { row_group_rows: 100, page_rows: 40, dictionary }).unwrap();
        let file = dir.join(format!("t_{n}_{dictionary:?}.parquet"));
        std::fs::write(&file, bytes).unwrap();
        let out = Command::new(&python).arg(&verify).arg(&file).arg(n.to_string()).output().unwrap();
        assert!(out.status.success(), "pyarrow rejected {n} rows {dictionary:?}:\n{}", String::from_utf8_lossy(&out.stderr));
    }
    let _ = std::fs::remove_dir_all(&dir);
}
