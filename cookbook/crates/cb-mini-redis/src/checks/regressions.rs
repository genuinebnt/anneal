//! Regression checks. Each one drives an [`Engine`] by hand: no executor thread, no timer, a clock that moves
//! only when told to. No sockets and no sleeps, so they are fast and exact.

use std::fs;
use std::io;
use std::sync::Arc;

use crossbeam_channel as xc;
use tokio::sync::{Notify, mpsc, oneshot};

use crate::checks::Report;
use crate::checks::durability::{
    r_directory_is_synced, r_fsync_errors_are_reported, r_log_failure_is_not_acknowledged,
    r_rewrite_keeps_its_handle, r_saves, r_shutdown_reports_failures,
    r_snapshot_contents_are_checked, r_truncate_is_synced,
};
use crate::checks::persistence::aof_cfg;
use crate::checks::support::{TempDir, arr, b, n};
use crate::clock::ManualClock;
use crate::config::{Config, Fsync};
use crate::engine::{BatchReply, Engine, Msg};
use crate::protocol::{Frame, Limits, ProtoError, encode, encode_cmd, parse, parse_command};

/// An engine driven by hand: no executor thread, no timer, a clock that moves only when told to.
pub(crate) struct Direct {
    pub(crate) e: Engine,
    pub(crate) rx: xc::Receiver<Msg>,
    clock: Arc<ManualClock>,
}

impl Direct {
    pub(crate) fn open(cfg: Config, clock: &Arc<ManualClock>) -> io::Result<Direct> {
        let (tx, rx) = xc::unbounded();
        let e = Engine::new(cfg, clock.clone(), tx)?;
        Ok(Direct {
            e,
            rx,
            clock: clock.clone(),
        })
    }
    pub(crate) fn mem() -> Direct {
        Direct::open(Config::default(), &ManualClock::new(1_000_000)).unwrap()
    }
    /// One pipelined batch from `conn`, executed but not yet committed.
    pub(crate) fn send(&mut self, conn: u64, cmds: &[&str]) -> oneshot::Receiver<BatchReply> {
        let (reply, answer) = oneshot::channel();
        let cmds = cmds
            .iter()
            .map(|c| c.split(' ').map(|w| w.as_bytes().to_vec()).collect())
            .collect();
        self.e.handle(Msg::Req { conn, cmds, reply });
        answer
    }
    fn batch(&mut self, conn: u64, cmds: &[&str]) -> Vec<Frame> {
        let mut answer = self.send(conn, cmds);
        assert!(self.e.commit(), "the log could not be written");
        answer.try_recv().expect("no reply").frames
    }
    pub(crate) fn ask(&mut self, conn: u64, cmd: &str) -> Frame {
        self.batch(conn, &[cmd]).remove(0)
    }
    pub(crate) fn finish_background_job(&mut self) {
        let done = self.rx.recv().expect("background job");
        self.e.handle(done);
        assert!(self.e.commit());
    }
}

fn simple(s: &str) -> Frame {
    Frame::Simple(s.into())
}

/// A deadline that passed while the server was down must not change what the records after it rebuild.
fn r_replay_past_deadline() {
    let dir = TempDir::new("r_replay");
    let clock = ManualClock::new(1_000_000);
    let cfg = aof_cfg(&dir.join("a.aof"), Fsync::No);
    let mut d = Direct::open(cfg.clone(), &clock).unwrap();
    // `kept` was alive when PERSIST ran; `short` was alive when it got its second element
    d.batch(1, &["SET kept v", "PEXPIRE kept 100", "PERSIST kept"]);
    d.batch(1, &["RPUSH short a", "PEXPIRE short 100", "RPUSH short b"]);
    drop(d);
    clock.advance(500);
    let mut d = Direct::open(cfg, &clock).unwrap();
    assert_eq!(d.ask(1, "GET kept"), b("v"), "a persisted key was lost");
    assert_eq!(d.ask(1, "PTTL kept"), n(-1));
    assert_eq!(
        d.ask(1, "EXISTS short"),
        n(0),
        "an expired list came back, rebuilt from its last records and without a deadline"
    );
}

fn r_rewrite_inside_multi() {
    let dir = TempDir::new("r_multi");
    let clock = ManualClock::new(1_000_000);
    let cfg = aof_cfg(&dir.join("a.aof"), Fsync::No);
    let mut d = Direct::open(cfg.clone(), &clock).unwrap();
    // SET x is still waiting for the log when EXEC starts, and nothing is logged after the rewrite
    let r = d.batch(1, &["SET x 1", "MULTI", "SET y 3", "BGREWRITEAOF", "EXEC"]);
    assert_eq!(
        r[4],
        Frame::Array(vec![
            Frame::ok(),
            simple("Background append only file rewriting scheduled")
        ])
    );
    d.finish_background_job();
    assert_eq!(d.e.stats.rewrites, 1);
    drop(d);
    let mut d = Direct::open(cfg, &clock).unwrap();
    assert_eq!(d.ask(1, "MGET x y"), arr(&["1", "3"]));
}

fn r_huge_blocking_timeout() {
    let mut d = Direct::mem();
    let mut waiting = d.send(1, &["BLPOP q 1e300"]);
    d.clock.advance(1_000_000_000);
    d.e.on_tick();
    assert!(d.e.commit());
    assert!(waiting.try_recv().is_err(), "a huge timeout expired");
    d.ask(2, "RPUSH q job");
    assert_eq!(waiting.try_recv().unwrap().frames, vec![arr(&["q", "job"])]);
}

fn r_exec_sees_expired_watch() {
    let mut d = Direct::mem();
    d.batch(1, &["SET w 1 PX 100", "WATCH w", "MULTI", "SET other 1"]);
    d.clock.advance(200); // nothing touches or samples `w`
    assert_eq!(d.ask(1, "EXEC"), Frame::NullArray);
    assert_eq!(d.ask(1, "EXISTS other"), n(0));
}

fn r_no_line_end_in_a_line_frame() {
    let mut d = Direct::mem();
    let (reply, mut answer) = oneshot::channel();
    let cmds = vec![vec![b"NO\r\n+OK\r\n:1".to_vec()]];
    d.e.handle(Msg::Req {
        conn: 1,
        cmds,
        reply,
    });
    assert!(d.e.commit());
    for frame in [
        answer.try_recv().unwrap().frames.remove(0),
        Frame::Simple("a\nb\r".into()),
    ] {
        let mut wire = Vec::new();
        encode(&frame, &mut wire);
        let ends = wire.iter().filter(|&&c| c == b'\r' || c == b'\n').count();
        assert_eq!(
            ends,
            2,
            "one frame, one line: {:?}",
            String::from_utf8_lossy(&wire)
        );
    }
}

fn r_bare_unsubscribe_count() {
    let mut d = Direct::mem();
    d.ask(1, "PSUBSCRIBE news.*");
    let nothing = |kind: &str| Frame::Array(vec![b(kind), Frame::Null, n(1)]);
    assert_eq!(d.ask(1, "UNSUBSCRIBE"), nothing("unsubscribe"));
    d.batch(1, &["SUBSCRIBE a", "PUNSUBSCRIBE"]);
    assert_eq!(d.ask(1, "PUNSUBSCRIBE"), nothing("punsubscribe"));
}

/// The log seeded from a snapshot must be published by rename. A hard link to the old (empty) log file
/// shows whether any byte was written into that file in place.
fn r_seed_is_atomic() {
    let dir = TempDir::new("r_seed");
    let clock = ManualClock::new(1_000_000);
    let (aof, rdb) = (dir.join("a.aof"), dir.join("d.mrdb"));
    let mut d = Direct::open(
        Config {
            rdb: Some(rdb.clone()),
            ..Config::default()
        },
        &clock,
    )
    .unwrap();
    d.batch(1, &["SET a 1", "SET b 2", "SAVE"]);
    fs::write(&aof, b"").unwrap();
    let old_file = dir.join("old-file");
    fs::hard_link(&aof, &old_file).unwrap();
    let cfg = Config {
        rdb: Some(rdb),
        ..aof_cfg(&aof, Fsync::Always)
    };
    drop(Direct::open(cfg.clone(), &clock).unwrap());
    assert_eq!(
        fs::read(&old_file).unwrap(),
        b"",
        "the log was written in place"
    );
    let mut d = Direct::open(cfg, &clock).unwrap();
    assert_eq!(d.ask(1, "MGET a b"), arr(&["1", "2"]));
}

fn r_input_limits() {
    let lim = Limits {
        max_line: 8,
        max_query: 64,
        ..Limits::default()
    };
    // the answer must not depend on how the bytes were cut into packets
    assert_eq!(parse(b"+1234567\r", &lim), Ok(None));
    assert!(parse(b"+1234567\r\n", &lim).unwrap().is_some());
    assert!(parse_command(b"ECHO abc\r", &lim).unwrap().is_none());
    assert!(parse_command(b"ECHO abc\r\n", &lim).unwrap().is_some());
    assert_eq!(
        parse_command(b"ECHO abcd\r\n", &lim),
        Err(ProtoError::LineTooLong)
    );
    let big = encode_cmd(&["0123456789"; 6]);
    for have in [65, big.len()] {
        assert_eq!(
            parse_command(&big[..have], &lim),
            Err(ProtoError::TooLarge("command")),
            "{have} bytes of one command"
        );
    }
    // the limit is for one command, not for what happens to be buffered behind it
    let many = encode_cmd(&["PING"]).repeat(20);
    assert!(parse_command(&many, &lim).unwrap().is_some());
}

/// Only an unfinished record at the end may be cut off. Anything else stops the start and changes nothing.
fn r_corrupt_log_is_refused() {
    let dir = TempDir::new("r_corrupt");
    let clock = ManualClock::new(1_000_000);
    let one = encode_cmd(&["SET", "a", "1"]);
    let two = encode_cmd(&["SET", "b", "2"]);
    for (i, middle) in [
        b"junk".to_vec(),
        b"*1\r\n:5\r\n".to_vec(),
        encode_cmd(&["NOSUCHCOMMAND"]),
    ]
    .into_iter()
    .enumerate()
    {
        let path = dir.join(&format!("{i}.aof"));
        let bytes = [one.clone(), middle, two.clone()].concat();
        fs::write(&path, &bytes).unwrap();
        let got = Direct::open(aof_cfg(&path, Fsync::No), &clock);
        assert_eq!(
            got.err().map(|e| e.kind()),
            Some(io::ErrorKind::InvalidData),
            "case {i}"
        );
        assert_eq!(fs::read(&path).unwrap(), bytes, "case {i} changed the log");
    }
}

/// A command that failed is not logged, even if looking up its keys expired one of them.
fn r_failed_command_is_not_logged() {
    let dir = TempDir::new("r_failed");
    let clock = ManualClock::new(1_000_000);
    let path = dir.join("a.aof");
    let mut d = Direct::open(aof_cfg(&path, Fsync::No), &clock).unwrap();
    d.ask(1, "SET dst v PX 100");
    clock.advance(200);
    assert!(matches!(d.ask(1, "RENAME missing dst"), Frame::Error(_)));
    assert!(!String::from_utf8_lossy(&fs::read(&path).unwrap()).contains("RENAME"));
}

fn r_waiters_are_woken() {
    let mut d = Direct::mem();
    let mut waiting = d.send(1, &["BLPOP dst 0"]);
    d.batch(2, &["RPUSH src x", "RENAME src dst"]);
    assert_eq!(
        waiting.try_recv().expect("RENAME woke nobody").frames,
        vec![arr(&["dst", "x"])]
    );
    // two keys get data in one transaction: the one pushed first is served first
    let mut waiting = d.send(1, &["BLPOP a b 0"]);
    d.batch(2, &["MULTI", "RPUSH b 1", "RPUSH a 2", "EXEC"]);
    assert_eq!(waiting.try_recv().unwrap().frames, vec![arr(&["b", "1"])]);
}

fn r_client_bookkeeping() {
    let mut d = Direct::mem();
    // one slow subscriber matched twice by one message is one disconnect
    let (push, _never_read) = mpsc::channel(1);
    push.try_send(Frame::ok()).unwrap(); // already full
    let kill = Some(Arc::new(Notify::new()));
    let state = d.e.client(7);
    (state.push, state.kill) = (Some(push), kill);
    d.batch(7, &["SUBSCRIBE a", "PSUBSCRIBE *"]);
    d.ask(1, "PUBLISH a hi");
    assert_eq!(d.e.stats.slow_kills, 1);
    // watching the same key again must not use more memory
    d.batch(2, &["WATCH k k", "WATCH k"]);
    assert_eq!(d.e.client(2).watched.len(), 1);
}

pub fn t_regressions() -> Report {
    let mut out = Report::new();
    let checks: &[(&str, fn())] = &[
        ("replay past a deadline", r_replay_past_deadline),
        ("BGREWRITEAOF inside MULTI", r_rewrite_inside_multi),
        ("huge BLPOP timeout", r_huge_blocking_timeout),
        ("EXEC and an expired watched key", r_exec_sees_expired_watch),
        ("line ends in line frames", r_no_line_end_in_a_line_frame),
        ("bare UNSUBSCRIBE count", r_bare_unsubscribe_count),
        ("log seeded by rename", r_seed_is_atomic),
        ("input limits", r_input_limits),
        ("corrupt log refused", r_corrupt_log_is_refused),
        ("failed command not logged", r_failed_command_is_not_logged),
        ("log write failure", r_log_failure_is_not_acknowledged),
        ("directory sync", r_directory_is_synced),
        ("truncate sync", r_truncate_is_synced),
        ("fsync errors", r_fsync_errors_are_reported),
        ("shutdown reports failures", r_shutdown_reports_failures),
        ("handle after a rewrite", r_rewrite_keeps_its_handle),
        ("SAVE and BGSAVE", r_saves),
        ("snapshot contents", r_snapshot_contents_are_checked),
        ("RENAME and key order wake waiters", r_waiters_are_woken),
        ("slow-kill count, repeated WATCH", r_client_bookkeeping),
    ];
    let failed: Vec<&str> = checks
        .iter()
        .filter(|(_, check)| std::panic::catch_unwind(check).is_err())
        .map(|(name, _)| *name)
        .collect();
    assert!(failed.is_empty(), "regression checks failed: {failed:?}");
    out.push(format!("  {} regression checks pass", checks.len()));
    out
}
