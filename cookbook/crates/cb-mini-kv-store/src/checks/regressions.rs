//! Regression checks, one per bug an earlier version had: a zero-filled log tail, a failed delete during compaction,
//! a half-written append, a reversed scan, the directory syncs, bad index offsets and a failed automatic flush.

use std::fs;
use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::Path;

use crate::error::{KvError, Result};
use crate::record::{Entry, Key, crc32};
use crate::sstable::{SsTable, sync_dir};
use crate::store::Store;

/// a log followed by zeros (any number of them) must open, keep every record and accept new writes after them
pub fn check_zero_filled_tail(dir: &Path) -> Result<()> {
    for zeros in [1usize, 7, 8, 9, 64, 4096] {
        let dir = dir.join(format!("zeros{zeros}"));
        let mut s = Store::open(&dir, 1 << 20)?;
        s.put(b"a", b"1")?;
        let good = s.wal_len();
        drop(s);
        OpenOptions::new()
            .append(true)
            .open(dir.join("wal.log"))?
            .write_all(&vec![0; zeros])?;
        let mut s = Store::open(&dir, 1 << 20)?;
        assert_eq!(s.wal_len(), good, "the {zeros} zeros are cut off");
        s.put(b"b", b"2")?;
        drop(s);
        let mut s = Store::open(&dir, 1 << 20)?;
        assert_eq!(s.get(b"a")?, Some(b"1".to_vec()));
        assert_eq!(s.get(b"b")?, Some(b"2".to_vec()));
    }
    Ok(())
}

/// let `ok` deletes succeed and fail the next one, for every `ok`: the open store and a reopened one must both still read the same.
/// `live` decides whether the compaction writes a new table or has nothing left to write.
pub fn check_failed_delete(dir: &Path) -> Result<()> {
    for live in [false, true] {
        for ok in 0..3 {
            let dir = dir.join(format!("delete{live}{ok}"));
            let mut s = Store::open(&dir, 1 << 20)?;
            s.put(b"gone", b"old")?;
            s.flush()?;
            if live {
                s.put(b"kept", b"yes")?;
            } else {
                s.put(b"gone", b"newer")?;
            }
            s.flush()?;
            s.delete(b"gone")?;
            s.flush()?;
            let want: Vec<(Key, Vec<u8>)> = live
                .then(|| (b"kept".to_vec(), b"yes".to_vec()))
                .into_iter()
                .collect();
            let mut done = 0;
            let failed = s.compact_with(|path| {
                if done == ok {
                    return Err(std::io::Error::other("injected delete failure"));
                }
                done += 1;
                fs::remove_file(path)
            });
            assert!(matches!(failed, Err(KvError::Io(_))));
            assert_eq!(s.scan(b"", b"\xff")?, want, "open store, {ok} deleted");
            assert_eq!(s.tables.len(), s.sst_files_on_disk()?);
            assert_eq!(s.get(b"gone")?, None);
            drop(s);
            let mut s = Store::open(&dir, 1 << 20)?;
            assert_eq!(s.scan(b"", b"\xff")?, want, "reopened, {ok} deleted");
            assert_eq!(s.get(b"gone")?, None);
        }
    }
    Ok(())
}

/// a write that fails after part of the frame reached the file must not hide the writes that come after it
pub fn check_partial_append(dir: &Path) -> Result<()> {
    for keep in [0, 1, 7, 8, 12] {
        let dir = dir.join(format!("keep{keep}"));
        let mut s = Store::open(&dir, 1 << 20)?;
        s.put(b"before", b"1")?;
        let failed = s
            .wal
            .append_with(b"lost", Some(b"x".as_slice()), |file, frame| {
                file.write_all(&frame[..keep])?;
                Err(std::io::Error::other("injected: disk full"))
            });
        assert!(matches!(failed, Err(KvError::Io(_))));
        s.put(b"after", b"2")?;
        drop(s);
        let mut s = Store::open(&dir, 1 << 20)?;
        assert_eq!(s.get(b"before")?, Some(b"1".to_vec()));
        assert_eq!(s.get(b"after")?, Some(b"2".to_vec()), "{keep} bytes kept");
        assert_eq!(s.get(b"lost")?, None);
    }
    // if the half frame cannot be removed either, no later write may be accepted. A read-only handle makes set_len fail.
    let dir = dir.join("stuck");
    let mut s = Store::open(&dir, 1 << 20)?;
    let log = dir.join("wal.log");
    let failed = s.wal.append_with(b"k", None, |file, _| {
        *file = File::open(&log)?;
        Err(std::io::Error::other("injected"))
    });
    assert!(matches!(failed, Err(KvError::Io(_))));
    assert!(matches!(s.put(b"later", b"v"), Err(KvError::LogUnusable)));
    assert_eq!(s.get(b"later")?, None);
    Ok(())
}

pub fn check_reversed_scan(dir: &Path) -> Result<()> {
    let mut s = Store::open(dir, 1 << 20)?;
    s.put(b"m", b"1")?; // the memtable must not be empty: an empty BTreeMap does not even look at the bounds
    assert!(s.scan(b"z", b"a")?.is_empty());
    assert!(s.scan(b"m", b"m")?.is_empty());
    Ok(())
}

/// what each directory sync saw: (number of tables, bytes in the log)
fn observed_sync(dir: &Path) -> std::io::Result<()> {
    let mut tables = 0;
    for entry in fs::read_dir(dir)? {
        tables += entry?.file_name().to_string_lossy().ends_with(".sst") as usize;
    }
    let log = fs::metadata(dir.join("wal.log"))?.len();
    SYNCS.with(|seen| seen.borrow_mut().push((tables, log)));
    sync_dir(dir)
}
thread_local!(static SYNCS: std::cell::RefCell<Vec<(usize, u64)>> = Default::default());

/// No test in a running system can see whether a sync was durable. These check what CAN be checked: the directory is synced
/// after the rename and before the log is emptied, after each delete, and a failed sync stops the step that depends on it.
pub fn check_directory_syncs(dir: &Path) -> Result<()> {
    let mut s = Store::open(&dir.join("order"), 1 << 20)?;
    s.dir_sync = observed_sync;
    let mut logs = Vec::new();
    for key in [b"a", b"b", b"c"] {
        s.put(key, b"v")?;
        logs.push(s.wal_len());
        s.flush()?;
    }
    let seen = SYNCS.with(|seen| std::mem::take(&mut *seen.borrow_mut()));
    assert_eq!(
        seen,
        vec![(1, logs[0]), (2, logs[1]), (3, logs[2])],
        "each table is in place and the log still full"
    );
    s.compact()?;
    let seen = SYNCS.with(|seen| std::mem::take(&mut *seen.borrow_mut()));
    let counts: Vec<usize> = seen.iter().map(|s| s.0).collect();
    assert_eq!(counts, [4, 3, 2, 1], "the new table, then every delete");

    let mut s = Store::open(&dir.join("failing"), 1 << 20)?;
    s.dir_sync = |_| Err(std::io::Error::other("injected: sync failed"));
    s.put(b"k", b"v")?;
    let log = s.wal_len();
    assert!(matches!(s.flush(), Err(KvError::Io(_))));
    assert_eq!(
        s.wal_len(),
        log,
        "the table's name may not be durable: keep the log"
    );
    assert_eq!(s.get(b"k")?, Some(b"v".to_vec()));
    s.dir_sync = sync_dir;
    s.flush()?;
    s.put(b"j", b"w")?;
    s.flush()?;
    // the first delete works and its sync fails: no further delete may follow
    let mut deletes = 0;
    s.dir_sync = |dir| {
        let old_gone = !SsTable::path_for(dir, 1).exists();
        if old_gone {
            Err(std::io::Error::other("injected"))
        } else {
            sync_dir(dir)
        }
    };
    let failed = s.compact_with(|path| {
        deletes += 1;
        fs::remove_file(path)
    });
    assert!(matches!(failed, Err(KvError::Io(_))));
    assert_eq!(deletes, 1);
    assert_eq!(s.tables.len(), s.sst_files_on_disk()?);
    assert_eq!(s.get(b"k")?, Some(b"v".to_vec()));
    assert_eq!(s.get(b"j")?, Some(b"w".to_vec()));
    Ok(())
}

/// a table whose checksum is right but whose index offsets are wrong must be refused when it is opened
pub fn check_bad_index_offsets(dir: &Path) -> Result<()> {
    fs::create_dir_all(dir)?;
    let entries: Vec<Entry> = (0..40)
        .map(|i| (format!("k{i:03}").into_bytes(), Some(vec![1])))
        .collect();
    let table = SsTable::write(dir, 1, &entries, sync_dir)?;
    let good = fs::read(&table.path)?;
    // the index: count, then three times [klen 4][key 4][offset 8]
    let offset_at = |i: usize| table.data_end as usize + 4 + i * 16 + 8;
    for (entry, offset) in [
        (0, 5u64),
        (2, 1),
        (1, 0),
        (2, table.data_end),
        (2, u64::MAX),
    ] {
        let mut bad = good.clone();
        bad[offset_at(entry)..offset_at(entry) + 8].copy_from_slice(&offset.to_le_bytes());
        let crc_at = bad.len() - 8;
        let crc = crc32(&bad[..crc_at]);
        bad[crc_at..crc_at + 4].copy_from_slice(&crc.to_le_bytes());
        fs::write(&table.path, bad)?;
        assert!(
            matches!(SsTable::open(&table.path, 1), Err(KvError::Corrupt(_))),
            "index entry {entry} with offset {offset}"
        );
    }
    Ok(())
}

/// when only the automatic flush fails, the write has happened and must be reported as done
pub fn check_failed_auto_flush(dir: &Path) -> Result<()> {
    let mut s = Store::open(dir, 1)?; // every write triggers a flush
    fs::create_dir(dir.join("sst_000001.tmp"))?; // and the flush will fail
    s.put(b"k", b"v")?;
    assert_eq!(s.stats.failed_auto_flushes, 1);
    assert_eq!(s.get(b"k")?, Some(b"v".to_vec()));
    assert!(s.wal_len() > 0);
    assert!(s.flush().is_err(), "an explicit flush still reports it");
    fs::remove_dir(dir.join("sst_000001.tmp"))?;
    s.put(b"j", b"w")?;
    assert_eq!((s.wal_len(), s.tables.len()), (0, 1));
    Ok(())
}
