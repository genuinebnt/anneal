//! The public API, used the way a reader would use it: open a folder, write, read, scan, flush, compact, reopen.

use mini_kv_store::checks::TempDir;
use mini_kv_store::{KvError, Store};

#[test]
fn writes_survive_a_reopen_with_or_without_a_flush() {
    let tmp = TempDir::new("kv_api_reopen").unwrap();
    let mut s = Store::open(tmp.path(), 1 << 20).unwrap();
    s.put(b"flushed", b"1").unwrap();
    s.flush().unwrap();
    s.put(b"logged", b"2").unwrap();
    drop(s);
    let mut s = Store::open(tmp.path(), 1 << 20).unwrap();
    assert_eq!(s.get(b"flushed").unwrap(), Some(b"1".to_vec()));
    assert_eq!(
        s.get(b"logged").unwrap(),
        Some(b"2".to_vec()),
        "replayed from the log"
    );
}

#[test]
fn scan_is_half_open_and_skips_deleted_keys() {
    let tmp = TempDir::new("kv_api_scan").unwrap();
    let mut s = Store::open(tmp.path(), 1 << 20).unwrap();
    for k in [b"a", b"b", b"c", b"d"] {
        s.put(k, b"v").unwrap();
    }
    s.flush().unwrap();
    s.delete(b"b").unwrap();
    let keys: Vec<Vec<u8>> = s
        .scan(b"a", b"d")
        .unwrap()
        .into_iter()
        .map(|(k, _)| k)
        .collect();
    assert_eq!(keys, [b"a".to_vec(), b"c".to_vec()]);
}

#[test]
fn compaction_keeps_what_reads_see() {
    let tmp = TempDir::new("kv_api_compact").unwrap();
    let mut s = Store::open(tmp.path(), 1 << 20).unwrap();
    for i in 0..5u8 {
        s.put(&[i], &[i, i]).unwrap();
        s.flush().unwrap();
    }
    s.delete(&[2]).unwrap();
    let before = s.scan(&[0], &[9]).unwrap();
    s.compact().unwrap();
    assert_eq!(s.scan(&[0], &[9]).unwrap(), before);
    assert!(
        s.wal_len() > 0,
        "compaction merges tables only: the delete still waits in the log"
    );
    assert_eq!(s.get(&[2]).unwrap(), None);
}

#[test]
fn errors_print_what_went_wrong() {
    assert_eq!(
        KvError::Corrupt("bad sstable index").to_string(),
        "corrupt data: bad sstable index"
    );
    assert_eq!(
        KvError::LogUnusable.to_string(),
        "the log is unusable after an earlier failure"
    );
}
