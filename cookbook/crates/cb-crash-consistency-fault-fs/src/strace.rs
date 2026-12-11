//! Turn the output of `strace -xx -e trace=%file,%desc -o log <program>` into a `Trace`: this is how a real program, with no
//! hooks and no source changes, becomes input to the explorer (the method of ALICE, which used strace-like interposition).
//!
//! `-xx` prints every string as `\xNN` bytes, so paths and data decode the same way. The parser keeps the state strace does not
//! print: which inode each descriptor refers to, each descriptor's offset, each inode's size. It understands the calls
//! programs use to change files (`openat`, `write`, `pwrite64`, `ftruncate`, `fsync`, `fdatasync`, `rename*`, `unlink*`,
//! `lseek`, `close`). A `write` to descriptor 1 is a MARKER: the program printing "ACK 7" to stdout is how a workload says
//! "I told my client operation 7 is done".

use std::collections::BTreeMap;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};

use crate::trace::{Ino, Op, Trace};

enum Handle {
    File { ino: Ino, pos: u64, append: bool },
    Dir,
    Other,
}

fn split_args(s: &str) -> Vec<String> {
    let (mut out, mut cur, mut depth, mut quoted) = (Vec::new(), String::new(), 0i32, false);
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' => {
                quoted = !quoted;
                cur.push(c);
            }
            '\\' if quoted => {
                cur.push(c);
                if let Some(n) = chars.next() {
                    cur.push(n);
                }
            }
            '[' | '{' | '(' if !quoted => {
                depth += 1;
                cur.push(c)
            }
            ']' | '}' | ')' if !quoted => {
                depth -= 1;
                cur.push(c)
            }
            ',' if !quoted && depth == 0 => {
                out.push(cur.trim().to_string());
                cur.clear();
            }
            _ => cur.push(c),
        }
    }
    if !cur.trim().is_empty() {
        out.push(cur.trim().to_string());
    }
    out
}

/// `"\x61\x62"` or `"abc"...` to bytes.
fn unquote(s: &str) -> Vec<u8> {
    let s = s.trim();
    let start = s.find('"').map_or(0, |i| i + 1);
    let end = s.rfind('"').filter(|&e| e >= start).unwrap_or(s.len());
    let b = &s.as_bytes()[start..end];
    let (mut out, mut i) = (Vec::new(), 0);
    while i < b.len() {
        if b[i] == b'\\' && i + 1 < b.len() {
            match b[i + 1] {
                b'x' if i + 3 < b.len() => {
                    out.push(u8::from_str_radix(std::str::from_utf8(&b[i + 2..i + 4]).unwrap_or("00"), 16).unwrap_or(0));
                    i += 4;
                }
                b'n' => (out.push(b'\n'), i += 2).1,
                b't' => (out.push(b'\t'), i += 2).1,
                b'r' => (out.push(b'\r'), i += 2).1,
                c => (out.push(c), i += 2).1,
            }
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    out
}

fn text(s: &str) -> String {
    String::from_utf8_lossy(&unquote(s)).into_owned()
}

fn number(s: &str) -> Option<u64> {
    let t = s.trim();
    let t = t.split(['<', ' ']).next()?;
    t.strip_prefix("0x").map_or_else(|| t.parse().ok(), |h| u64::from_str_radix(h, 16).ok())
}

pub fn parse(log: &str, workdir: &str) -> Result<Trace, String> {
    let workdir = workdir.trim_end_matches('/');
    let mut ops: Vec<Op> = Vec::new();
    let mut fds: BTreeMap<u64, Handle> = BTreeMap::new();
    let mut names: BTreeMap<String, Ino> = BTreeMap::new();
    let mut sizes: BTreeMap<Ino, u64> = BTreeMap::new();
    let mut next_ino: Ino = 1;
    // A path inside the working directory, as a flat name; `None` for anything else.
    let local = |p: &str| -> Result<Option<String>, String> {
        match p.strip_prefix(workdir).and_then(|r| r.strip_prefix('/')) {
            Some(n) if n.contains('/') => Err(format!("{p}: subdirectories are not supported")),
            Some(n) => Ok(Some(n.to_string())),
            None => Ok(None),
        }
    };
    for line in log.lines() {
        let Some(open) = line.find('(') else { continue };
        let Some(eq) = line.rfind(" = ") else { continue };
        // strace pads short calls with spaces before the `=`, so the call ends at the last `)` before it.
        let close = line[..eq].trim_end().len().saturating_sub(1);
        if close < open || !line[..eq].trim_end().ends_with(')') {
            continue;
        }
        let name = line[..open].trim();
        let args = split_args(&line[open + 1..close]);
        let ret = line[eq + 3..].trim();
        if ret.starts_with('-') {
            continue; // the call failed: it changed nothing
        }
        let rv = number(ret);
        let a = |i: usize| args.get(i).map(String::as_str).unwrap_or("");
        match name {
            "open" | "openat" | "creat" => {
                let (path_arg, flags) = match name {
                    "openat" => (a(1), a(2).to_string()),
                    "creat" => (a(0), "O_CREAT|O_TRUNC|O_WRONLY".to_string()),
                    _ => (a(0), a(1).to_string()),
                };
                let path = text(path_arg);
                let fd = rv.ok_or("open without a descriptor")?;
                let handle = if path.trim_end_matches('/') == workdir {
                    Handle::Dir
                } else if let Some(n) = local(&path)? {
                    let ino = match names.get(&n) {
                        Some(&ino) => {
                            if flags.contains("O_TRUNC") {
                                ops.push(Op::Truncate { ino, len: 0 });
                                sizes.insert(ino, 0);
                            }
                            ino
                        }
                        None => {
                            let ino = next_ino;
                            next_ino += 1;
                            names.insert(n.clone(), ino);
                            sizes.insert(ino, 0);
                            ops.push(Op::Create { path: n, ino });
                            ino
                        }
                    };
                    Handle::File { ino, pos: 0, append: flags.contains("O_APPEND") }
                } else {
                    Handle::Other
                };
                fds.insert(fd, handle);
            }
            "close" => {
                if let Some(fd) = number(a(0)) {
                    fds.remove(&fd);
                }
            }
            "write" | "pwrite64" => {
                let fd = number(a(0)).unwrap_or(u64::MAX);
                let mut data = unquote(a(1));
                data.truncate(rv.unwrap_or(0) as usize);
                if fd == 1 {
                    ops.push(Op::Marker(String::from_utf8_lossy(&data).trim().to_string()));
                } else if let Some(Handle::File { ino, pos, append }) = fds.get_mut(&fd) {
                    let size = sizes.entry(*ino).or_default();
                    let off = if name == "pwrite64" { number(a(3)).unwrap_or(0) } else if *append { *size } else { *pos };
                    if name == "write" {
                        *pos = off + data.len() as u64;
                    }
                    *size = (*size).max(off + data.len() as u64);
                    if !data.is_empty() {
                        ops.push(Op::Write { ino: *ino, off, data });
                    }
                }
            }
            "lseek" => {
                if let (Some(Handle::File { pos, .. }), Some(p)) = (number(a(0)).and_then(|fd| fds.get_mut(&fd)), rv) {
                    *pos = p;
                }
            }
            "ftruncate" => {
                if let Some(Handle::File { ino, .. }) = number(a(0)).and_then(|fd| fds.get(&fd)) {
                    let len = number(a(1)).unwrap_or(0);
                    sizes.insert(*ino, len);
                    ops.push(Op::Truncate { ino: *ino, len });
                }
            }
            "fsync" | "fdatasync" => match number(a(0)).and_then(|fd| fds.get(&fd)) {
                Some(Handle::File { ino, .. }) => ops.push(Op::Fsync { ino: *ino }),
                Some(Handle::Dir) => ops.push(Op::FsyncDir),
                _ => {}
            },
            "rename" | "renameat" | "renameat2" => {
                let (f, t) = if name == "rename" { (a(0), a(1)) } else { (a(1), a(3)) };
                let (from, to) = (local(&text(f))?, local(&text(t))?);
                if let (Some(from), Some(to)) = (from, to) {
                    if let Some(ino) = names.remove(&from) {
                        names.insert(to.clone(), ino);
                    }
                    ops.push(Op::Rename { from, to });
                }
            }
            "unlink" | "unlinkat" => {
                let p = if name == "unlink" { a(0) } else { a(1) };
                if let Some(n) = local(&text(p))? {
                    names.remove(&n);
                    ops.push(Op::Unlink { path: n });
                }
            }
            _ => {}
        }
    }
    Ok(Trace { ops, start: 0 })
}

/// Run `program <which> <dir>` under strace in a scratch directory and parse what it did. `None` when strace is missing or
/// may not trace here (no ptrace permission), so callers can skip rather than fail.
pub fn trace_workload(program: &Path, which: &str) -> Option<Trace> {
    static RUNS: AtomicU64 = AtomicU64::new(0); // tests run in threads of one process: each run needs its own directory
    let work = std::env::temp_dir().join(format!("anneal_strace_{which}_{}_{}", std::process::id(), RUNS.fetch_add(1, Ordering::Relaxed)));
    let _ = std::fs::remove_dir_all(&work);
    std::fs::create_dir_all(&work).ok()?;
    let (log, data) = (work.join("strace.log"), work.join("data"));
    let status = Command::new("strace")
        .args(["-xx", "-s", "1000000", "-e", "trace=%file,%desc", "-o"])
        .arg(&log)
        .arg(program)
        .arg(which)
        .arg(&data)
        .stdout(Stdio::null()) // the workload's ACK lines are still seen by strace as writes to descriptor 1
        .status()
        .ok()?;
    let parsed = status.success().then(|| parse(&std::fs::read_to_string(&log).ok()?, data.to_str()?).ok()).flatten();
    let _ = std::fs::remove_dir_all(&work);
    parsed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_small_log_becomes_the_expected_trace() {
        let log = r#"openat(AT_FDCWD, "\x2f\x74\x2f\x64\x2f\x61\x2e\x74\x6d\x70", O_WRONLY|O_CREAT|O_TRUNC|O_CLOEXEC, 0666) = 3</t/d/a.tmp>
write(3</t/d/a.tmp>, "\x68\x69\x0a", 3) = 3
fsync(3</t/d/a.tmp>)                    = 0
close(3</t/d/a.tmp>)                    = 0
rename("\x2f\x74\x2f\x64\x2f\x61\x2e\x74\x6d\x70", "\x2f\x74\x2f\x64\x2f\x61") = 0
openat(AT_FDCWD, "\x2f\x74\x2f\x64", O_RDONLY|O_CLOEXEC) = 4</t/d>
fsync(4</t/d>)                          = 0
write(1</dev/pts/0>, "\x41\x43\x4b\x20\x31\x0a", 6) = 6
openat(AT_FDCWD, "\x2f\x74\x2f\x64\x2f\x7a", O_RDONLY) = -1 ENOENT (No such file or directory)
"#;
        let t = parse(log, "/t/d").unwrap();
        assert_eq!(
            t.ops,
            vec![
                Op::Create { path: "a.tmp".into(), ino: 1 },
                Op::Write { ino: 1, off: 0, data: b"hi\n".to_vec() },
                Op::Fsync { ino: 1 },
                Op::Rename { from: "a.tmp".into(), to: "a".into() },
                Op::FsyncDir,
                Op::Marker("ACK 1".into()),
            ]
        );
    }

    #[test]
    fn append_and_pwrite_offsets_follow_the_file_size() {
        let log = r#"openat(AT_FDCWD, "\x2f\x74\x2f\x77", O_WRONLY|O_CREAT|O_APPEND, 0666) = 3</t/w>
write(3</t/w>, "\x61\x61", 2) = 2
write(3</t/w>, "\x62", 1) = 1
pwrite64(3</t/w>, "\x7a", 1, 0) = 1
"#;
        let t = parse(log, "/t").unwrap();
        let offs: Vec<u64> = t.ops.iter().filter_map(|o| if let Op::Write { off, .. } = o { Some(*off) } else { None }).collect();
        assert_eq!(offs, vec![0, 2, 0]);
    }
}
