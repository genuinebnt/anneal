//! Small durability protocols, written against `Recorder`, each in a buggy and a fixed form. They are the exercises: what
//! the explorer reports for the buggy forms is the bug, in the crash state that exposes it.
//!
//! Part 1, replacing a file ("save the config"): versions 1, 2, 3 are written in turn, and an operation is ACKed once the
//! program believes the new version is in place. The check has two halves: ATOMICITY (after any crash the file holds one
//! whole, previously written version, never a mix and never nothing) and DURABILITY (it is at least as new as the last ACK).
//!
//! Part 2, an append-only log: each record is `[len][crc][bytes]`; recovery keeps the longest valid prefix. ACK follows the
//! append. The check is the same pair: a prefix of what was appended, and at least as long as what was acknowledged.

use std::path::Path;

use crate::explore::Verdict;
use crate::trace::{Recorder, Trace};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Replace {
    /// Truncate the file and write the new bytes over it. A crash between the two leaves nothing.
    InPlace,
    /// Write `config.tmp`, rename over `config`: atomic by name, but nothing forced the data to disk first.
    RenameNoSync,
    /// As above plus `fsync(tmp)` before the rename: the file is whole when the name appears. The rename itself may not survive.
    SyncThenRename,
    /// As above plus `fsync(dir)` after the rename: now the ACK is honest.
    SyncRenameSyncDir,
}

pub const VERSIONS: [&[u8]; 3] = [b"config version one, a few bytes\n", b"config version two, rather longer than one\n", b"config version three\n"];

pub fn replace_trace(v: Replace) -> Trace {
    let mut r = Recorder::new();
    // The program starts with version 0 already durable: an old file, created and synced earlier.
    let f = r.create("config");
    r.append(f, b"config version zero\n");
    r.fsync(f);
    r.fsync_dir();
    r.start_here();
    for data in VERSIONS {
        match v {
            Replace::InPlace => {
                let f = r.open("config").unwrap();
                r.truncate(f, 0);
                r.append(f, data);
                r.fsync(f);
            }
            _ => {
                let t = r.create("config.tmp");
                r.append(t, data);
                if v != Replace::RenameNoSync {
                    r.fsync(t);
                }
                r.rename("config.tmp", "config");
                if v == Replace::SyncRenameSyncDir {
                    r.fsync_dir();
                }
            }
        }
        r.marker("ACK");
    }
    r.trace
}

/// Every version the file may legitimately hold, oldest first (index 0 is the pre-existing one).
fn all_versions() -> Vec<Vec<u8>> {
    std::iter::once(b"config version zero\n".to_vec()).chain(VERSIONS.iter().map(|v| v.to_vec())).collect()
}

pub fn check_replace(dir: &Path, acked: usize) -> Result<Verdict, String> {
    let got = std::fs::read(dir.join("config")).map_err(|e| format!("the config file is gone after the crash ({e})"))?;
    let versions = all_versions();
    let Some(v) = versions.iter().position(|x| *x == got) else {
        return Err(format!("config holds {} bytes that are no version ever written: {:?}", got.len(), String::from_utf8_lossy(&got)));
    };
    Ok(if v < acked { Verdict::DurabilityLoss { acked, recovered: v } } else { Verdict::Fine })
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Append {
    /// Append, ACK. Nothing is ever synced.
    NoSync,
    /// `fsync` the log after each append, but never sync the directory after creating it.
    SyncFileOnly,
    /// `fsync` the log after each append and `fsync` the directory once after creating the file.
    SyncBoth,
}

pub const RECORDS: [&[u8]; 5] = [b"alpha", b"bravo-bravo", b"charlie", b"delta-delta-delta", b"echo"];

fn crc(data: &[u8]) -> u32 {
    let mut c = !0u32;
    for &b in data {
        c ^= b as u32;
        for _ in 0..8 {
            c = if c & 1 == 1 { (c >> 1) ^ 0xEDB8_8320 } else { c >> 1 };
        }
    }
    !c
}

fn frame(payload: &[u8]) -> Vec<u8> {
    let mut f = (payload.len() as u32).to_le_bytes().to_vec();
    f.extend_from_slice(&crc(payload).to_le_bytes());
    f.extend_from_slice(payload);
    f
}

pub fn append_trace(v: Append) -> Trace {
    let mut r = Recorder::new();
    let f = r.create("log");
    if v == Append::SyncBoth {
        r.fsync_dir();
    }
    for rec in RECORDS {
        r.append(f, &frame(rec));
        if v != Append::NoSync {
            r.fsync(f);
        }
        r.marker("ACK");
    }
    r.trace
}

/// The records a recovery would accept: whole frames from the start, stopping at the first short, zero-length or bad one.
pub fn read_log(bytes: &[u8]) -> Vec<Vec<u8>> {
    let (mut out, mut at) = (Vec::new(), 0);
    while let Some(h) = bytes.get(at..at + 8) {
        let len = u32::from_le_bytes(h[..4].try_into().unwrap()) as usize;
        let want = u32::from_le_bytes(h[4..].try_into().unwrap());
        let Some(p) = bytes.get(at + 8..at + 8 + len) else { break };
        if len == 0 || crc(p) != want {
            break;
        }
        out.push(p.to_vec());
        at += 8 + len;
    }
    out
}

pub fn check_append(dir: &Path, acked: usize) -> Result<Verdict, String> {
    let bytes = std::fs::read(dir.join("log")).unwrap_or_default(); // no file is a valid empty log
    let got = read_log(&bytes);
    for (i, rec) in got.iter().enumerate() {
        if rec.as_slice() != RECORDS[i] {
            return Err(format!("recovered record {i} is {:?}, not a prefix of what was appended", String::from_utf8_lossy(rec)));
        }
    }
    Ok(if got.len() < acked { Verdict::DurabilityLoss { acked, recovered: got.len() } } else { Verdict::Fine })
}
