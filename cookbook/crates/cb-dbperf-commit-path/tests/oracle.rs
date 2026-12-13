use dbperf_commit::crc;
use dbperf_commit::log::{Log, Mode};
use dbperf_commit::record::*;
use perf_measure::rng::Rng;
use std::sync::Arc;
use std::time::Duration;

fn tmp(name: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("dbperf-commit-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    d.join(name)
}

#[test]
fn crc_matches_the_check_value_and_the_two_versions_agree() {
    assert_eq!(crc::bytewise(0, b"123456789"), 0xCBF4_3926);
    assert_eq!(crc::slice8(0, b"123456789"), 0xCBF4_3926);
    let mut r = Rng(4);
    for len in 0..200usize {
        let d: Vec<u8> = (0..len).map(|_| r.below(256) as u8).collect();
        assert_eq!(crc::bytewise(0, &d), crc::slice8(0, &d), "len {len}");
        // incremental equals one shot
        let cut = len / 3;
        assert_eq!(crc::slice8(crc::slice8(0, &d[..cut]), &d[cut..]), crc::slice8(0, &d));
    }
}

fn sample(n: usize) -> (Vec<u8>, Vec<Vec<u8>>) {
    let mut r = Rng(9);
    let mut buf = Vec::new();
    let mut pays = Vec::new();
    for i in 0..n {
        let p: Vec<u8> = (0..r.below(40)).map(|_| r.below(256) as u8).collect();
        encode(&mut buf, i as u64 + 1, &p, Checksum::Slice8);
        pays.push(p);
    }
    (buf, pays)
}

#[test]
fn scan_round_trips_and_stops_at_every_torn_tail() {
    let (buf, pays) = sample(20);
    let (recs, valid) = scan(&buf);
    assert_eq!(recs.len(), 20);
    assert_eq!(valid, buf.len());
    for (r, p) in recs.iter().zip(&pays) {
        assert_eq!(r.payload(&buf), &p[..]);
    }
    let last_start = recs[19].start;
    for cut in last_start..buf.len() {
        let (r, v) = scan(&buf[..cut]);
        assert_eq!(r.len(), 19, "cut at {cut}");
        assert_eq!(v, last_start);
    }
}

#[test]
fn a_flipped_bit_cuts_the_log_at_that_record() {
    let (mut buf, _) = sample(10);
    let (recs, _) = scan(&buf);
    for victim in [0usize, 4, 9] {
        let mut b = buf.clone();
        let at = recs[victim].start + 3; // inside the length field
        b[at] ^= 0x10;
        let (r, _) = scan(&b);
        assert_eq!(r.len(), victim);
        let mut b = buf.clone();
        let at = recs[victim].end - 1; // last payload byte (or header byte for an empty payload)
        b[at] ^= 0x01;
        let (r, _) = scan(&b);
        assert_eq!(r.len(), victim);
    }
    buf.extend_from_slice(&[0u8; 100]); // a preallocated zero tail is not a record
    assert_eq!(scan(&buf).0.len(), 10);
}

fn run(mode: Mode, prealloc: u64, threads: usize, per: usize) -> (Arc<Log>, Vec<u8>) {
    let path = tmp(&format!("t{}", Rng(threads as u64 * 31 + per as u64).next_u64()));
    let log = Arc::new(Log::create(&path, mode, prealloc).unwrap());
    let hs: Vec<_> = (0..threads)
        .map(|t| {
            let log = log.clone();
            std::thread::spawn(move || {
                for i in 0..per {
                    let p = format!("t{t}-i{i}").into_bytes();
                    let lsn = log.commit(&p);
                    // durability oracle: once commit returns, the record is in the file
                    if i % 17 == 0 {
                        let (recs, _) = scan(&log.read_all());
                        let rec = recs.iter().find(|r| r.lsn == lsn).expect("acked record missing from the file");
                        assert_eq!(rec.payload(&log.read_all()), &p[..]);
                        assert!(log.flushed_lsn() >= lsn);
                    }
                }
            })
        })
        .collect();
    for h in hs {
        h.join().unwrap();
    }
    let all = log.read_all();
    let _ = std::fs::remove_file(path);
    (log, all)
}

fn check_complete(all: &[u8], threads: usize, per: usize) {
    let (recs, _) = scan(all);
    assert_eq!(recs.len(), threads * per);
    for (i, r) in recs.iter().enumerate() {
        assert_eq!(r.lsn, i as u64 + 1, "lsns are contiguous and in file order");
    }
    let mut seen = std::collections::HashSet::new();
    for r in &recs {
        assert!(seen.insert(r.payload(all).to_vec()), "duplicate payload");
    }
    for t in 0..threads {
        let mut next = 0;
        for r in &recs {
            let s = String::from_utf8(r.payload(all).to_vec()).unwrap();
            if let Some(rest) = s.strip_prefix(&format!("t{t}-i")) {
                assert_eq!(rest.parse::<usize>().unwrap(), next, "a thread's commits stay in order");
                next += 1;
            }
        }
        assert_eq!(next, per);
    }
}

#[test]
fn sync_each_keeps_every_commit() {
    let (log, all) = run(Mode::SyncEach, 0, 4, 60);
    check_complete(&all, 4, 60);
    assert_eq!(log.syncs.load(std::sync::atomic::Ordering::Relaxed), 240);
}

#[test]
fn group_commit_keeps_every_commit_and_batches() {
    let (log, all) = run(Mode::Group { window: Duration::from_micros(500) }, 0, 8, 80);
    check_complete(&all, 8, 80);
    let s = log.syncs.load(std::sync::atomic::Ordering::Relaxed);
    assert!(s < 640, "a window of 500 us with 8 writers must share syncs; saw {s} for 640 commits");
}

#[test]
fn a_preallocated_log_scans_to_the_same_records() {
    let (_, all) = run(Mode::Group { window: Duration::ZERO }, 1 << 20, 4, 50);
    assert!(all.len() >= 1 << 20);
    check_complete(&all, 4, 50);
}

/// Every sync call of this platform works on a log: the commits come back from the file whichever one they waited for.
#[test]
fn every_sync_call_keeps_the_committed_records() {
    use dbperf_commit::sync::Sync;
    #[cfg(target_os = "macos")]
    let calls = [Sync::Std, Sync::Fsync, Sync::Fdatasync, Sync::Barrier];
    #[cfg(not(target_os = "macos"))]
    let calls = [Sync::Std, Sync::Fsync];
    for (i, call) in calls.into_iter().enumerate() {
        let log = Log::create_synced(&tmp(&format!("s{i}")), Mode::Group { window: Duration::ZERO }, 4096, call).unwrap();
        for n in 0..5u8 {
            log.commit(&[n; 16]);
        }
        let bytes = log.read_all();
        let (recs, _) = scan(&bytes);
        assert_eq!(recs.len(), 5, "{call:?}");
        assert_eq!(recs[4].payload(&bytes), &[4u8; 16]);
    }
}
