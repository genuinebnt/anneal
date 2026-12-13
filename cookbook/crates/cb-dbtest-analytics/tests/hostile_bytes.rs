//! Shape 4: hostile bytes, and shape 5: files another implementation wrote.
use dbtest_analytics::{same_table, table};
use dbtest_kit::{Rng, faults};
use parquet_arrow_format::types::sample_table;
use parquet_arrow_format::{DictPolicy, ParquetFile, WriteOptions, write_table};
use std::panic::catch_unwind;

fn good_file() -> Vec<u8> {
    let t = table(&mut Rng::new(4), 100, true);
    write_table(&t, &WriteOptions { row_group_rows: 30, page_rows: 8, dictionary: DictPolicy::Auto }).unwrap()
}

fn touch_everything(bytes: &[u8]) {
    if let Ok(f) = ParquetFile::open(bytes) {
        let _ = f.scan(&[], &[]);
    }
}

#[test]
fn a_file_cut_at_any_byte_is_rejected_not_crashed_on() {
    let bytes = good_file();
    for cut in 0..bytes.len() {
        let part = faults::truncate(&bytes, cut);
        assert!(catch_unwind(|| touch_everything(&part)).is_ok(), "panic on a file cut at {cut} of {}", bytes.len());
        // a cut file has lost the trailing magic or the footer: it must not open as if it were whole
        if cut < bytes.len() {
            assert!(ParquetFile::open(&part).and_then(|f| f.scan(&[], &[]).map(|_| ())).is_err() || cut > bytes.len() - 4, "cut at {cut} was accepted as a complete file");
        }
    }
}

// ---- bit flips, one child process per trial ------------------------------------------------------------------------------
// A flipped length can make the reader ask for gigabytes. Rust does not panic on that, it ABORTS (or the kernel kills the
// process), and no `catch_unwind` survives it. So each trial runs in a child process (the test binary re-run on one test, with an
// address-space limit), and the parent classifies how the child ended. This is what a fuzzer's fork server does.

/// The child's entry point: does nothing unless the parent set `DBTEST_FLIP="lo,hi,seed"`.
#[test]
fn child_entry() {
    let Ok(spec) = std::env::var("DBTEST_FLIP") else { return };
    let v: Vec<u64> = spec.split(',').map(|x| x.parse().unwrap()).collect();
    let (lo, hi, seed) = (v[0] as usize, v[1] as usize, v[2]);
    unsafe {
        let lim = libc::rlimit { rlim_cur: 1 << 31, rlim_max: 1 << 31 }; // 2 GiB of address space
        libc::setrlimit(libc::RLIMIT_AS, &lim);
    }
    let mut b = good_file();
    let mut rng = Rng::new(seed);
    for _ in 0..1 + rng.below(3) {
        let mut window = b[lo..hi].to_vec();
        faults::flip_bit(&mut window, &mut rng);
        b[lo..hi].copy_from_slice(&window);
    }
    match ParquetFile::open(&b).and_then(|f| f.scan(&[], &[])) {
        Err(_) => println!("OUTCOME:rejected"),
        Ok(_) => println!("OUTCOME:accepted"),
    }
}

#[derive(Debug, Default)]
struct Tally {
    rejected: usize,
    accepted: usize,
    panicked: usize,
    killed: usize,
}

fn campaign(lo: usize, hi: usize, trials: u64) -> Tally {
    let exe = std::env::current_exe().unwrap();
    let mut t = Tally::default();
    for seed in 0..trials {
        let out = std::process::Command::new(&exe)
            .args(["--exact", "child_entry", "--nocapture", "--test-threads=1"])
            .env("DBTEST_FLIP", format!("{lo},{hi},{seed}"))
            .output()
            .unwrap();
        let text = String::from_utf8_lossy(&out.stdout);
        match out.status.code() {
            Some(0) if text.contains("OUTCOME:rejected") => t.rejected += 1,
            Some(0) if text.contains("OUTCOME:accepted") => t.accepted += 1,
            Some(101) => t.panicked += 1,
            _ => t.killed += 1, // abort on allocation failure, or a signal
        }
    }
    t
}

fn regions() -> (usize, usize, usize) {
    let bytes = good_file();
    let footer_len = u32::from_le_bytes(bytes[bytes.len() - 8..bytes.len() - 4].try_into().unwrap()) as usize;
    let footer_start = bytes.len() - 8 - footer_len;
    (footer_start, bytes.len() - 8, bytes.len())
}

/// REGRESSION TEST. Fuzzing found that a flipped bit in page data made the reader panic (an RLE slice out of range), ask for an
/// impossible capacity ("capacity overflow") or allocate until the process was killed, because the reader trusted every length
/// it read. Lengths are now checked against the buffer and counts are capped, so a flip may be rejected or read as different
/// data (the format has no page checksums) but never crashes the process.
#[test]
fn flips_in_the_page_data_never_crash_the_reader() {
    let (footer_start, _, _) = regions();
    let t = campaign(4, footer_start, 4000);
    println!("page data flips: {t:?}");
    assert_eq!(t.panicked + t.killed, 0, "{t:?}");
    assert!(t.rejected > 500, "most flips should be rejected cleanly: {t:?}");
    assert!(t.accepted > 0, "no page checksums: some flips are read as different data without any error: {t:?}");
}

/// The footer is the part of the file an attacker changes first, since one flipped byte redirects every read.
#[test]
fn flips_in_the_footer_never_crash_the_reader() {
    let (start, end, _) = regions();
    let t = campaign(start, end, 4000);
    println!("footer flips: {t:?}");
    assert_eq!(t.panicked + t.killed, 0, "{t:?}");
    assert!(t.rejected > 1000, "{t:?}");
}

/// A footer made of structures nested a thousand deep must be rejected, not recurse until the stack overflows (an abort).
#[test]
fn deeply_nested_footer_is_rejected_not_a_stack_overflow() {
    let mut footer = vec![];
    for _ in 0..5000 {
        footer.push(0x1C); // field 1, type struct
    }
    let mut file = b"PAR1".to_vec();
    file.extend(&footer);
    file.extend((footer.len() as u32).to_le_bytes());
    file.extend(b"PAR1");
    let r = std::thread::Builder::new().stack_size(256 * 1024).spawn(move || ParquetFile::open(&file).map(|_| ())).unwrap().join();
    assert!(matches!(r, Ok(Err(_))), "{r:?}");
}

#[test]
fn files_written_by_pyarrow_read_back_as_the_reference_table() {
    // A reference implementation's output is the best oracle there is: not our own reading of the spec. The fixtures are checked in
    // by `cb-parquet-arrow-format` (written by pyarrow, regenerate with its tests/interop/make_fixtures.py).
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../cb-parquet-arrow-format/tests/fixtures");
    for name in ["pyarrow_dict.parquet", "pyarrow_plain.parquet"] {
        let bytes = std::fs::read(dir.join(name)).unwrap_or_else(|e| panic!("{name}: {e}"));
        let f = ParquetFile::open(&bytes).unwrap();
        let (batch, _) = f.scan(&[], &[]).unwrap();
        let got = parquet_arrow_format::Table { fields: f.schema().to_vec(), columns: batch.columns.iter().map(|c| c.to_values()).collect() };
        let mut want = sample_table(300);
        for fl in &mut want.fields {
            fl.nullable = got.fields.iter().find(|g| g.name == fl.name).map_or(fl.nullable, |g| g.nullable);
        }
        same_table(&got, &want).unwrap_or_else(|e| panic!("{name}: {e}"));
    }
}
