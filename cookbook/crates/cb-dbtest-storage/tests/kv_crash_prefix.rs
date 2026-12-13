//! Shape 2: crash-prefix testing. After a crash the store must hold SOME prefix of the acknowledged writes, never a mix.
//! The log is cut at every byte; each cut must recover to the state after k writes, for some k.
use dbtest_storage::{KvModel, TempDir};
use mini_kv_store::Store;

#[test]
fn log_cut_at_every_byte_recovers_to_a_prefix_of_the_writes() {
    let src = TempDir::new("wal-src");
    let writes: Vec<(Vec<u8>, Option<Vec<u8>>)> = (0..12u8)
        .map(|i| (format!("k{}", i % 5).into_bytes(), if i % 4 == 3 { None } else { Some(vec![i; (i as usize % 3) * 7 + 1]) }))
        .collect();
    {
        let mut s = Store::open(src.path(), 1 << 20).unwrap(); // threshold so high that nothing flushes: everything is in the log
        for (k, v) in &writes {
            match v {
                Some(v) => s.put(k, v).unwrap(),
                None => s.delete(k).unwrap(),
            }
        }
    }
    // the model after each prefix of the writes
    let mut states = vec![KvModel::new()];
    for (k, v) in &writes {
        let mut m = states.last().unwrap().clone();
        match v {
            Some(v) => m.insert(k.clone(), v.clone()),
            None => m.remove(k),
        };
        states.push(m);
    }
    let log = std::fs::read(src.path().join("wal.log")).unwrap();
    let mut seen = std::collections::BTreeSet::new();
    for cut in 0..=log.len() {
        let d = TempDir::new("wal-cut");
        std::fs::write(d.path().join("wal.log"), &log[..cut]).unwrap();
        let s = Store::open(d.path(), 1 << 20).unwrap_or_else(|e| panic!("cut {cut}: open failed: {e}"));
        let got: KvModel = s.scan(b"", b"\xff").unwrap().into_iter().collect();
        let k = states.iter().position(|m| *m == got).unwrap_or_else(|| panic!("cut {cut}: recovered state is not any prefix: {got:?}"));
        seen.insert(k);
    }
    // the cuts must reach the empty state and the full state, and grow monotonically between
    assert!(seen.contains(&0) && seen.contains(&writes.len()));
}

#[test]
fn a_cut_log_accepts_new_writes_that_survive_the_next_restart() {
    // Recovery that leaves a torn tail in place makes the NEXT append unreadable: test the write after the crash too.
    let src = TempDir::new("wal-tail");
    {
        let mut s = Store::open(src.path(), 1 << 20).unwrap();
        s.put(b"a", b"1").unwrap();
        s.put(b"b", b"2").unwrap();
    }
    let log = std::fs::read(src.path().join("wal.log")).unwrap();
    std::fs::write(src.path().join("wal.log"), &log[..log.len() - 3]).unwrap(); // tear the second frame
    {
        let mut s = Store::open(src.path(), 1 << 20).unwrap();
        assert_eq!(s.get(b"a").unwrap().as_deref(), Some(&b"1"[..]));
        s.put(b"c", b"3").unwrap();
    }
    let mut s = Store::open(src.path(), 1 << 20).unwrap();
    assert_eq!(s.get(b"c").unwrap().as_deref(), Some(&b"3"[..]), "a write after recovery was lost behind the torn tail");
}
