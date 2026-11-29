//! The first checks the binary runs: a short demo session, the merge on its own, and a damaged table that must be
//! refused.

use std::fs;
use std::path::Path;

use crate::error::{KvError, Result};
use crate::merge::merge_sources;
use crate::store::Store;

/// A short session: two flushes that shadow a value and delete another, a crash, WAL replay, and a compaction that
/// keeps only the newest live value. Returns the line the binary prints.
pub fn demo(dir: &Path) -> Result<String> {
    let mut s = Store::open(dir, 1 << 20)?;
    s.put(b"apple", b"red")?;
    s.put(b"banana", b"yellow")?;
    s.flush()?; // table 1
    s.put(b"apple", b"green")?; // shadows the table-1 value
    s.delete(b"banana")?; // tombstone shadows table 1
    s.flush()?; // table 2
    assert_eq!(s.get(b"apple")?, Some(b"green".to_vec()));
    assert_eq!(s.get(b"banana")?, None);
    s.put(b"cherry", b"dark")?; // memtable + WAL only
    drop(s); // simulated crash
    let mut s = Store::open(dir, 1 << 20)?;
    assert_eq!(
        s.get(b"cherry")?,
        Some(b"dark".to_vec()),
        "WAL replay restored the unflushed write"
    );
    let before = s.tables.len();
    s.compact()?;
    assert_eq!(s.tables.len(), 1);
    let kept = s.tables[0].read_all()?;
    assert_eq!(
        kept,
        vec![(b"apple".to_vec(), Some(b"green".to_vec()))],
        "old versions and the tombstone are gone"
    );
    Ok(format!(
        "demo: {before} tables -> {} after compaction; recovered unflushed write from the WAL",
        s.tables.len()
    ))
}

/// merge unit check: newest version wins, tombstone dropped only when asked
pub fn check_merge() {
    let newer = vec![(b"a".to_vec(), Some(b"2".to_vec())), (b"b".to_vec(), None)];
    let older = vec![
        (b"a".to_vec(), Some(b"1".to_vec())),
        (b"b".to_vec(), Some(b"x".to_vec())),
        (b"c".to_vec(), Some(b"3".to_vec())),
    ];
    assert_eq!(
        merge_sources(vec![newer.clone(), older.clone()], true),
        vec![
            (b"a".to_vec(), Some(b"2".to_vec())),
            (b"c".to_vec(), Some(b"3".to_vec()))
        ]
    );
    assert_eq!(merge_sources(vec![newer, older], false).len(), 3);
}

/// a corrupted table must be detected, not silently served
pub fn check_corrupt_table(cdir: &Path) -> Result<()> {
    let mut s = Store::open(cdir, 1 << 20)?;
    s.put(b"k", b"v")?;
    s.flush()?;
    let sst = s.tables[0].path.clone();
    drop(s);
    let mut bytes = fs::read(&sst)?;
    bytes[2] ^= 0xFF;
    fs::write(&sst, bytes)?;
    assert!(matches!(
        Store::open(cdir, 1 << 20),
        Err(KvError::Corrupt(_))
    ));
    Ok(())
}
