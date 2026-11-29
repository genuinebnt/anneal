//! Regression checks of the disk paths. A recording hook watches every sync call and can make one fail, so the
//! checks can see that each failure is reported and nothing unsafe is acknowledged.

use std::fs::{self, File};
use std::io;
use std::sync::Arc;
use std::time::{Duration, Instant};

use crossbeam_channel as xc;
use tokio::sync::oneshot;

use crate::checks::Report;
use crate::checks::persistence::aof_cfg;
use crate::checks::regressions::Direct;
use crate::checks::support::TempDir;
use crate::clock::{ManualClock, SystemClock};
use crate::config::{Config, Fsync, IoHook, IoOp};
use crate::engine::Msg;
use crate::protocol::{Frame, crc32, encode_cmd};
use crate::server::start;
use crate::snapshot::{RDB_MAGIC, rdb_decode};

/// A hook that records every place it is asked about and fails at one of them, if told to.
fn recording(fail: Option<IoOp>) -> (IoHook, Arc<std::sync::Mutex<Vec<IoOp>>>) {
    let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
    let log = seen.clone();
    let hook = IoHook(Some(Arc::new(move |op| {
        log.lock().unwrap().push(op);
        if fail == Some(op) {
            Err(io::Error::other("injected"))
        } else {
            Ok(())
        }
    })));
    (hook, seen)
}

/// New and renamed files are followed by a sync of their directory, and its failure is not ignored.
/// This shows that the calls are made, not that a disk keeps its promise through a power cut.
pub(crate) fn r_directory_is_synced() {
    use IoOp::{DirSync, FileSync, RewriteRenamed};
    let dir = TempDir::new("r_dirsync");
    let clock = ManualClock::new(1_000_000);
    let (io, seen) = recording(None);
    let cfg = Config {
        io,
        rdb: Some(dir.join("d.mrdb")),
        ..aof_cfg(&dir.join("a.aof"), Fsync::No)
    };
    let mut d = Direct::open(cfg, &clock).unwrap();
    let take = || std::mem::take(&mut *seen.lock().unwrap());
    assert_eq!(take(), [DirSync], "a new log");
    d.ask(1, "SAVE");
    assert_eq!(take(), [FileSync, DirSync], "SAVE");
    d.ask(1, "BGREWRITEAOF");
    d.finish_background_job();
    assert_eq!(take(), [FileSync, RewriteRenamed, DirSync], "rewrite");

    let (io, _) = recording(Some(DirSync));
    let cfg = Config {
        io,
        ..aof_cfg(&dir.join("b.aof"), Fsync::No)
    };
    assert!(Direct::open(cfg, &clock).is_err(), "failure at start");
    // after a rewrite's rename the new name may not last, so nothing more may be acknowledged
    let mut d = Direct::open(aof_cfg(&dir.join("c.aof"), Fsync::No), &clock).unwrap();
    d.ask(1, "BGREWRITEAOF");
    d.e.cfg.io = recording(Some(DirSync)).0;
    let done = d.rx.recv().unwrap();
    d.e.handle(done);
    assert!(!d.e.commit(), "failure after a rewrite was ignored");
}

pub(crate) fn r_truncate_is_synced() {
    let dir = TempDir::new("r_truncsync");
    let clock = ManualClock::new(1_000_000);
    let torn = [encode_cmd(&["SET", "a", "1"]), b"*3\r\n$3\r\nSE".to_vec()].concat();
    let open = |name: &str, fail| {
        let path = dir.join(name);
        fs::write(&path, &torn).unwrap();
        let (io, seen) = recording(fail);
        let cfg = Config {
            io,
            ..aof_cfg(&path, Fsync::No)
        };
        let ok = Direct::open(cfg, &clock).is_ok();
        let synced = seen.lock().unwrap().contains(&IoOp::TruncateSync);
        (ok, synced)
    };
    assert_eq!(open("a.aof", None), (true, true));
    assert_eq!(open("b.aof", Some(IoOp::TruncateSync)), (false, true));
}

/// An `everysec` engine with one unsynced write whose fsync is due now.
fn due_for_fsync(dir: &TempDir, io: IoHook) -> Direct {
    let cfg = Config {
        io,
        ..aof_cfg(&dir.join("a.aof"), Fsync::EverySec)
    };
    let mut d = Direct::open(cfg, &ManualClock::new(1_000_000)).unwrap();
    d.ask(1, "SET a 1");
    let a = d.e.aof.as_mut().unwrap();
    a.last_sync = Instant::now().checked_sub(Duration::from_secs(2)).unwrap();
    d
}

pub(crate) fn r_fsync_errors_are_reported() {
    let dir = TempDir::new("r_everysec");
    let mut d = due_for_fsync(&dir, recording(Some(IoOp::EverySecSync)).0);
    d.e.everysec_sync();
    d.e.join_syncer();
    assert!(!d.e.commit(), "a failed everysec fsync was ignored");

    let dir = TempDir::new("r_always");
    let (io, _) = recording(Some(IoOp::AppendSync));
    let cfg = Config {
        io,
        ..aof_cfg(&dir.join("a.aof"), Fsync::Always)
    };
    let mut d = Direct::open(cfg, &ManualClock::new(1_000_000)).unwrap();
    let mut answer = d.send(1, &["SET a 1"]);
    assert!(!d.e.commit(), "a failed fsync was ignored");
    assert!(
        answer.try_recv().is_err(),
        "an unsynced write was acknowledged"
    );
}

/// Runs the real executor loop up to a shutdown; true if it reported success.
fn shuts_down_cleanly(d: Direct) -> bool {
    let (ack, mut answer) = oneshot::channel();
    d.e.tx.send(Msg::Shutdown(ack)).unwrap();
    d.e.run(d.rx);
    answer.try_recv().is_ok()
}

pub(crate) fn r_shutdown_reports_failures() {
    let dir = TempDir::new("r_final");
    let cfg = |fail| Config {
        io: recording(fail).0,
        ..aof_cfg(&dir.join("a.aof"), Fsync::No)
    };
    let clock = ManualClock::new(1_000_000);
    assert!(shuts_down_cleanly(Direct::open(cfg(None), &clock).unwrap()));
    let failing = Direct::open(cfg(Some(IoOp::FinalSync)), &clock).unwrap();
    assert!(
        !shuts_down_cleanly(failing),
        "a failed last fsync was not reported"
    );

    // The helper's fsync fails, but not before the executor starts waiting for it. Without the wait the
    // executor would report success while the helper is still held here.
    let dir = TempDir::new("r_join");
    let (release, held) = xc::bounded::<()>(1);
    let io = IoHook(Some(Arc::new(move |op| match op {
        IoOp::EverySecSync => {
            let _ = held.recv();
            Err(io::Error::other("injected"))
        }
        IoOp::SyncerJoin => {
            let _ = release.send(());
            Ok(())
        }
        _ => Ok(()),
    })));
    let mut d = due_for_fsync(&dir, io);
    d.e.everysec_sync();
    assert!(
        !shuts_down_cleanly(d),
        "shutdown did not wait for the fsync"
    );
}

/// After a rewrite the server appends through the handle it renamed into place. Reopening the file could
/// fail and leave appends going to the replaced one; here the new file turns read-only right after the rename.
pub(crate) fn r_rewrite_keeps_its_handle() {
    let dir = TempDir::new("r_handle");
    let clock = ManualClock::new(1_000_000);
    let path = dir.join("a.aof");
    let mut d = Direct::open(aof_cfg(&path, Fsync::No), &clock).unwrap();
    d.ask(1, "SET a 1");
    let renamed = path.clone();
    d.e.cfg.io = IoHook(Some(Arc::new(move |op| {
        if op == IoOp::RewriteRenamed {
            let mut p = fs::metadata(&renamed)?.permissions();
            p.set_readonly(true);
            fs::set_permissions(&renamed, p)?;
        }
        Ok(())
    })));
    d.ask(1, "BGREWRITEAOF");
    d.finish_background_job();
    d.ask(1, "SET b 2");
    drop(d);
    let on_disk = String::from_utf8_lossy(&fs::read(&path).unwrap()).into_owned();
    assert!(
        on_disk.contains("$1\r\nb"),
        "the write after the rewrite is not in the log"
    );
}

/// A write that did not reach the log is never acknowledged, and the server takes no more.
pub(crate) fn r_log_failure_is_not_acknowledged() {
    let dir = TempDir::new("r_fail");
    let clock = ManualClock::new(1_000_000);
    let path = dir.join("a.aof");
    let mut d = Direct::open(aof_cfg(&path, Fsync::Always), &clock).unwrap();
    d.ask(1, "SET a 1");
    d.e.aof.as_mut().unwrap().file = File::open(&path).unwrap(); // read-only: every append fails
    let mut answer = d.send(1, &["SET b 2"]);
    assert!(!d.e.commit(), "the failure was ignored");
    assert!(answer.try_recv().is_err(), "a lost write was acknowledged");
}

pub(crate) fn r_saves() {
    let dir = TempDir::new("r_saves");
    let clock = ManualClock::new(1_000_000);
    let cfg = Config {
        rdb: Some(dir.join("no-such-dir").join("d.mrdb")),
        ..Config::default()
    };
    let mut d = Direct::open(cfg, &clock).unwrap();
    d.ask(1, "SET a 1");
    d.ask(1, "BGSAVE");
    assert_eq!(
        d.ask(2, "SAVE"),
        Frame::err("ERR Background save already in progress")
    );
    d.finish_background_job();
    let info = d.ask(1, "INFO").text();
    assert!(
        info.contains("rdb_changes_since_last_save:1\r"),
        "a failed BGSAVE counted as a save"
    );
    // a snapshot in the middle of a transaction would hold half of it
    for cmd in ["SAVE", "BGSAVE"] {
        d.ask(1, "MULTI");
        assert!(matches!(d.ask(1, cmd), Frame::Error(_)), "{cmd} was queued");
        assert!(d.ask(1, "EXEC").text().starts_with("EXECABORT"));
    }
}

/// A checksum only detects damage: contents behind a correct one are still checked.
pub(crate) fn r_snapshot_contents_are_checked() {
    let sealed = |body: &[u8]| {
        let mut o = [RDB_MAGIC, body].concat();
        o.extend(crc32(&o).to_le_bytes());
        o
    };
    let blob = |s: &str| [&(s.len() as u32).to_le_bytes()[..], s.as_bytes()].concat();
    let count = |c: u32| c.to_le_bytes().to_vec();
    let entry = |ty: u8, flag: u8, rest: Vec<u8>| [vec![ty, flag], blob("k"), rest].concat();
    let good = entry(0, 0, blob("v"));
    assert!(rdb_decode(&sealed(&[good.clone(), vec![0xFF]].concat())).is_ok());
    let nan = f64::NAN.to_bits().to_le_bytes().to_vec();
    let bad = [
        ("empty list", entry(1, 0, count(0))), // LPOP on it would panic the executor
        ("unknown flag", entry(0, 2, blob("v"))),
        (
            "NaN score",
            entry(4, 0, [count(1), nan, blob("m")].concat()),
        ),
        (
            "member twice",
            entry(3, 0, [count(2), blob("m"), blob("m")].concat()),
        ),
        ("key twice", [good.clone(), good.clone()].concat()),
    ];
    for (what, body) in bad {
        let bytes = sealed(&[body, vec![0xFF]].concat());
        assert!(rdb_decode(&bytes).is_err(), "{what} was accepted");
    }
    let trailing = sealed(&[good, vec![0xFF, 0]].concat());
    assert!(
        rdb_decode(&trailing).is_err(),
        "trailing bytes were accepted"
    );
}

pub async fn t_server_shutdown_failure() -> Report {
    let dir = TempDir::new("r_server_stop");
    let cfg = Config {
        io: recording(Some(IoOp::FinalSync)).0,
        ..aof_cfg(&dir.join("a.aof"), Fsync::No)
    };
    let srv = start(cfg, Arc::new(SystemClock)).await.unwrap();
    assert!(
        srv.shutdown().await.is_err(),
        "Server::shutdown hid a failed fsync"
    );
    Report::new()
}
