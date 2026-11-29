//! Checks of the log and the snapshot: replay, rewrite, crash recovery at every cut point, the fsync policies,
//! and 2000 damaged snapshots that must all be rejected.

use std::fs;
use std::io;
use std::path::Path;
use std::sync::Arc;
use std::time::Instant;

use crate::checks::Report;
use crate::checks::support::{TempDir, b, dump_all, mem_server, n};
use crate::client::Client;
use crate::clock::{ManualClock, Rng, SystemClock};
use crate::config::{Config, Fsync};
use crate::protocol::Frame;
use crate::server::start;
use crate::snapshot::rdb_decode;

type Unit = Vec<Vec<&'static str>>;

/// A script of atomic units (a transaction is ONE unit): the committed prefix after unit j is well defined.
fn units() -> Vec<Unit> {
    let one = |c: &[&'static str]| -> Unit { vec![c.to_vec()] };
    let mut u: Vec<Unit> = vec![
        one(&["SET", "a", "1"]),
        one(&["INCR", "a"]),
        one(&["RPUSH", "l", "x", "y", "z"]),
        one(&["HSET", "h", "f", "1", "g", "2"]),
        one(&["SADD", "s", "a", "b", "c"]),
        one(&["ZADD", "z", "1", "a", "2", "b"]),
        one(&["EXPIRE", "a", "100"]),
        one(&["LPOP", "l"]),
        one(&["HINCRBY", "h", "f", "5"]),
        one(&["SREM", "s", "b"]),
        one(&["ZINCRBY", "z", "2.5", "a"]),
        one(&["SET", "t", "v", "PX", "50000"]),
        one(&["MSET", "m1", "1", "m2", "2"]),
        vec![
            vec!["MULTI"],
            vec!["SET", "tx1", "1"],
            vec!["RPUSH", "tx2", "q"],
            vec!["INCR", "a"],
            vec!["EXEC"],
        ],
        one(&["RENAME", "m1", "m3"]),
        one(&["DEL", "m2"]),
        one(&["LPUSH", "l2", "1", "2", "3"]),
        one(&["LTRIM", "l2", "0", "0"]),
        one(&["SETEX", "se", "30", "v"]),
        one(&["PERSIST", "t"]),
        one(&["ZREM", "z", "b"]),
        one(&["HDEL", "h", "g"]),
        one(&["GETSET", "a", "new"]),
        one(&["BLPOP", "l", "0"]),
    ];
    u.extend((0..40).map(|_| one(&["INCR", "ctr"])));
    u
}

async fn run_unit(c: &mut Client, u: &Unit) {
    for cmd in u {
        let r = c.cmd(cmd).await.unwrap();
        assert!(!matches!(r, Frame::Error(_)), "{cmd:?} -> {r:?}");
    }
}

pub(crate) fn aof_cfg(path: &Path, p: Fsync) -> Config {
    Config {
        aof: Some((path.to_path_buf(), p)),
        active_expire_every: None,
        ..Config::default()
    }
}

pub async fn t_aof() -> Report {
    let mut out = Report::new();
    let dir = TempDir::new("aof");
    let path = dir.join("appendonly.aof");
    let us = units();
    // reference: the state after every prefix of the script, computed on a server with no persistence at all
    let (refsrv, _) = mem_server().await;
    let mut rc = Client::connect(refsrv.addr).await.unwrap();
    let mut expected = vec![dump_all(&mut rc).await];
    for u in &us {
        run_unit(&mut rc, u).await;
        expected.push(dump_all(&mut rc).await);
    }
    refsrv.shutdown().await.unwrap();

    // 1. fsync=always: record the file size after each acknowledged unit
    let clock = ManualClock::new(1_000_000);
    let srv = start(aof_cfg(&path, Fsync::Always), clock.clone())
        .await
        .unwrap();
    let mut c = Client::connect(srv.addr).await.unwrap();
    let (mut sizes, t0) = (vec![0u64], Instant::now());
    for u in &us {
        run_unit(&mut c, u).await;
        sizes.push(fs::metadata(&path).unwrap().len());
    }
    let always_ms = t0.elapsed().as_secs_f64() * 1000.0;
    assert!(
        sizes.windows(2).all(|w| w[0] < w[1]),
        "every acknowledged write is already in the file"
    );
    let fsyncs = c.info_u64("aof_fsyncs").await;
    assert!(
        fsyncs >= us.len() as u64,
        "always: at least one fsync per acknowledged unit ({fsyncs})"
    );
    let state_a = dump_all(&mut c).await;
    assert_eq!(state_a, *expected.last().unwrap());
    srv.shutdown().await.unwrap();
    let full = fs::read(&path).unwrap();

    // 2. replay on startup reproduces the state exactly
    let srv = start(aof_cfg(&path, Fsync::Always), clock.clone())
        .await
        .unwrap();
    let mut c = Client::connect(srv.addr).await.unwrap();
    assert_eq!(dump_all(&mut c).await, state_a);
    assert_eq!(c.info_u64("aof_truncated_bytes").await, 0);
    // 3. rewrite: compaction alone, then a rewrite while writes keep arriving
    let before = c.info_u64("aof_current_size").await;
    assert!(matches!(
        c.cmd(&["BGREWRITEAOF"]).await.unwrap(),
        Frame::Simple(_)
    ));
    c.wait_info("aof_rewrites", |v| v == 1).await;
    let compact = c.info_u64("aof_current_size").await;
    assert!(
        compact < before,
        "rewrite must shrink a log full of overwrites ({before} -> {compact})"
    );
    assert_eq!(dump_all(&mut c).await, state_a);
    let mut cmds: Vec<Vec<&str>> = vec![vec!["BGREWRITEAOF"]];
    cmds.extend((0..200).map(|_| vec!["INCR", "ctr"]));
    let r = c.pipeline(&cmds).await.unwrap();
    assert!(matches!(&r[0], Frame::Simple(s) if s.starts_with("Background")));
    c.wait_info("aof_rewrites", |v| v == 2).await;
    assert_eq!(c.info_u64("aof_rewrite_in_progress").await, 0);
    assert_eq!(c.cmd(&["GET", "ctr"]).await.unwrap(), b("240"));
    let state_b = dump_all(&mut c).await;
    srv.shutdown().await.unwrap();
    let srv = start(aof_cfg(&path, Fsync::Always), clock.clone())
        .await
        .unwrap();
    let mut c = Client::connect(srv.addr).await.unwrap();
    assert_eq!(
        dump_all(&mut c).await,
        state_b,
        "rewritten AOF replays to the same state"
    );
    srv.shutdown().await.unwrap();
    out.push(format!(
        "  aof: {} units, replay == original; rewrite {before} -> {compact} bytes; a second rewrite with 200 concurrent INCRs loses none; state identical after restart",
        us.len()
    ));

    // 4. crash recovery: cut the log at many points (mid-record, last byte, record boundary) and restart
    let mut cuts = 0;
    for j in [0usize, 2, 5, 12, 13, 14, 20, 23, us.len() - 1] {
        for cut in [
            sizes[j],
            sizes[j] + (sizes[j + 1] - sizes[j]) / 2,
            sizes[j + 1] - 1,
        ] {
            let p = dir.join(&format!("crash{cuts}.aof"));
            fs::write(&p, &full[..cut as usize]).unwrap();
            let srv = start(aof_cfg(&p, Fsync::No), clock.clone()).await.unwrap();
            let mut c = Client::connect(srv.addr).await.unwrap();
            assert_eq!(
                dump_all(&mut c).await,
                expected[j],
                "cut at {cut} inside unit {j}: must equal the committed prefix"
            );
            assert_eq!(c.info_u64("aof_truncated_bytes").await, cut - sizes[j]);
            c.cmd(&["SET", "after", "1"]).await.unwrap(); // appending after recovery must start on a clean boundary
            srv.shutdown().await.unwrap();
            let srv = start(aof_cfg(&p, Fsync::No), clock.clone()).await.unwrap();
            let mut c = Client::connect(srv.addr).await.unwrap();
            let mut d = dump_all(&mut c).await;
            assert!(d.iter().any(|l| l.starts_with("after string")));
            d.retain(|l| !l.starts_with("after "));
            assert_eq!(d, expected[j]);
            srv.shutdown().await.unwrap();
            cuts += 1;
        }
    }
    out.push(format!(
        "  aof crash recovery: {cuts} truncation points (incl. inside a MULTI/EXEC block) all recover exactly the committed prefix and keep appending cleanly"
    ));

    // 5. the three fsync policies
    let mut row = vec![];
    for (pol, name) in [
        (Fsync::No, "no"),
        (Fsync::EverySec, "everysec"),
        (Fsync::Always, "always"),
    ] {
        let p = dir.join(&format!("{name}.aof"));
        let srv = start(aof_cfg(&p, pol), Arc::new(SystemClock))
            .await
            .unwrap();
        let mut c = Client::connect(srv.addr).await.unwrap();
        let t0 = Instant::now();
        for i in 0..30 {
            c.cmd(&["SET", &format!("k{i}"), "v"]).await.unwrap();
        }
        let ms = t0.elapsed().as_secs_f64() * 1000.0;
        match pol {
            Fsync::No => assert_eq!(c.info_u64("aof_fsyncs").await, 0),
            Fsync::EverySec => {
                c.wait_info("aof_fsyncs", |v| v >= 1).await;
            }
            Fsync::Always => assert!(c.info_u64("aof_fsyncs").await >= 30),
        }
        assert!(fs::metadata(&p).unwrap().len() > 0);
        srv.shutdown().await.unwrap();
        let srv = start(aof_cfg(&p, pol), Arc::new(SystemClock))
            .await
            .unwrap();
        let mut c = Client::connect(srv.addr).await.unwrap();
        assert_eq!(
            c.cmd(&["DBSIZE"]).await.unwrap(),
            n(30),
            "graceful shutdown flushed everything"
        );
        srv.shutdown().await.unwrap();
        row.push(format!("{name}: {ms:.1} ms/30 writes"));
    }
    out.push(format!(
        "  fsync policies (30 sequential SETs): {} (always: {always_ms:.0} ms for {} units)",
        row.join(", "),
        us.len()
    ));
    out
}

pub async fn t_rdb() -> Report {
    let mut out = Report::new();
    let dir = TempDir::new("rdb");
    let path = dir.join("dump.mrdb");
    let clock = ManualClock::new(1_000_000);
    let cfg = Config {
        rdb: Some(path.clone()),
        active_expire_every: None,
        ..Config::default()
    };
    let srv = start(cfg.clone(), clock.clone()).await.unwrap();
    let mut c = Client::connect(srv.addr).await.unwrap();
    for u in &units() {
        run_unit(&mut c, u).await;
    }
    c.cmd(&["SET", "gone", "v", "PX", "100"]).await.unwrap();
    c.cmd(&["ZADD", "fz", "-inf", "lo", "0.1", "frac", "+inf", "hi"])
        .await
        .unwrap();
    c.cmd(&["SET", "bin", "\u{0}\u{1}\r\n\u{ff}"])
        .await
        .unwrap();
    clock.advance(200);
    let state = dump_all(&mut c).await;
    assert!(!state.iter().any(|l| l.starts_with("gone ")));
    assert_eq!(c.cmd(&["SAVE"]).await.unwrap(), Frame::ok());
    let size = fs::metadata(&path).unwrap().len();
    c.cmd(&["INCR", "ctr"]).await.unwrap();
    assert_eq!(c.info_u64("rdb_changes_since_last_save").await, 1);
    assert!(matches!(
        c.cmd(&["BGSAVE"]).await.unwrap(),
        Frame::Simple(_)
    ));
    c.wait_info("rdb_saves", |v| v == 2).await;
    c.wait_info("rdb_bgsave_in_progress", |v| v == 0).await;
    srv.shutdown().await.unwrap();
    let srv = start(cfg.clone(), clock.clone()).await.unwrap();
    let mut c = Client::connect(srv.addr).await.unwrap();
    let mut restored = dump_all(&mut c).await;
    let ctr = restored.iter().position(|l| l.starts_with("ctr ")).unwrap();
    assert!(
        restored.remove(ctr).contains("\"41\""),
        "BGSAVE captured the INCR made after SAVE"
    );
    let mut want = state.clone();
    want.remove(want.iter().position(|l| l.starts_with("ctr ")).unwrap());
    assert_eq!(restored, want);
    srv.shutdown().await.unwrap();
    // corruption: any flipped bit or truncation is detected by the checksum and refuses to start
    let good = fs::read(&path).unwrap();
    let mut rng = Rng(11);
    for _ in 0..2000 {
        let mut bad = good.clone();
        if rng.chance(30) {
            bad.truncate(rng.below(bad.len() as u64) as usize);
        } else {
            let i = rng.below(bad.len() as u64) as usize;
            bad[i] ^= 1 << rng.below(8);
        }
        assert!(rdb_decode(&bad).is_err());
    }
    let mut bad = good.clone();
    bad[good.len() / 2] ^= 0x40;
    fs::write(&path, &bad).unwrap();
    let err = start(cfg, clock.clone())
        .await
        .err()
        .expect("corrupt snapshot must not load");
    assert_eq!(err.kind(), io::ErrorKind::InvalidData);
    out.push(format!(
        "  rdb: SAVE+BGSAVE round trip ({size} bytes, expired key skipped, -inf/+inf/fractions/binary exact); 2000 corruptions all rejected: {err}"
    ));
    out
}
