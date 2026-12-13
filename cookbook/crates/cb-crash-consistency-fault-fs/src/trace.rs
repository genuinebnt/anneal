//! The vocabulary: what a program asked the filesystem to do, in order. This is the level ALICE (Pillai et al., OSDI 2014)
//! works at: not disk blocks, but the system calls whose durability the program must reason about.
//!
//! One flat directory. Files are INODES; a name in the directory points at an inode, so a rename moves a name and a write goes
//! to the inode, however it was reached. That is why "write, close, rename" and "rename, then write through the old handle"
//! mean different things after a crash.

use std::collections::BTreeMap;

pub type Ino = u32;

#[derive(Clone, Debug, PartialEq)]
pub enum Op {
    /// A new name for a new, empty inode (`open` with `O_CREAT` on a missing file).
    Create { path: String, ino: Ino },
    Write { ino: Ino, off: u64, data: Vec<u8> },
    Truncate { ino: Ino, len: u64 },
    Rename { from: String, to: String },
    Unlink { path: String },
    /// `fsync`/`fdatasync` on a file: its data and size ops so far are durable when it returns.
    Fsync { ino: Ino },
    /// `fsync` on the directory: its name operations (create, rename, unlink) so far are durable.
    FsyncDir,
    /// Not a syscall: something the program said (an acknowledgement to its client). Crash points are counted against these.
    Marker(String),
}

impl Op {
    /// An operation that changes the disk (as opposed to a sync or a marker).
    pub fn persistable(&self) -> bool {
        !matches!(self, Op::Fsync { .. } | Op::FsyncDir | Op::Marker(_))
    }
    pub fn is_name_op(&self) -> bool {
        matches!(self, Op::Create { .. } | Op::Rename { .. } | Op::Unlink { .. })
    }
    pub fn describe(&self) -> String {
        match self {
            Op::Create { path, ino } => format!("create {path} (inode {ino})"),
            Op::Write { ino, off, data } => format!("write inode {ino} [{off}, {}) {} bytes", off + data.len() as u64, data.len()),
            Op::Truncate { ino, len } => format!("truncate inode {ino} to {len}"),
            Op::Rename { from, to } => format!("rename {from} -> {to}"),
            Op::Unlink { path } => format!("unlink {path}"),
            Op::Fsync { ino } => format!("fsync inode {ino}"),
            Op::FsyncDir => "fsync directory".into(),
            Op::Marker(m) => format!("marker {m}"),
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct Trace {
    pub ops: Vec<Op>,
    /// Operations before this index are the starting state: already durable, and no crash is tried inside them.
    pub start: usize,
}

impl Trace {
    pub fn markers_before(&self, i: usize) -> usize {
        self.ops[..i].iter().filter(|o| matches!(o, Op::Marker(_))).count()
    }
}

/// An open file in a `Recorder`.
#[derive(Clone, Copy, Debug)]
pub struct Fd(pub Ino);

/// Builds a trace from a program written against a tiny filesystem API. Nothing touches the real disk.
#[derive(Default)]
pub struct Recorder {
    pub trace: Trace,
    next_ino: Ino,
    names: BTreeMap<String, Ino>,
    sizes: BTreeMap<Ino, u64>,
}

impl Recorder {
    pub fn new() -> Self {
        Self { next_ino: 1, ..Default::default() }
    }
    /// `open(name, O_CREAT | O_TRUNC)`.
    pub fn create(&mut self, name: &str) -> Fd {
        if let Some(&ino) = self.names.get(name) {
            self.trace.ops.push(Op::Truncate { ino, len: 0 });
            self.sizes.insert(ino, 0);
            return Fd(ino);
        }
        let ino = self.next_ino;
        self.next_ino += 1;
        self.names.insert(name.into(), ino);
        self.sizes.insert(ino, 0);
        self.trace.ops.push(Op::Create { path: name.into(), ino });
        Fd(ino)
    }
    pub fn open(&mut self, name: &str) -> Option<Fd> {
        self.names.get(name).map(|&i| Fd(i))
    }
    pub fn write_at(&mut self, fd: Fd, off: u64, data: &[u8]) {
        let end = off + data.len() as u64;
        let size = self.sizes.entry(fd.0).or_default();
        *size = (*size).max(end);
        self.trace.ops.push(Op::Write { ino: fd.0, off, data: data.to_vec() });
    }
    pub fn append(&mut self, fd: Fd, data: &[u8]) {
        let off = self.sizes.get(&fd.0).copied().unwrap_or(0);
        self.write_at(fd, off, data);
    }
    pub fn truncate(&mut self, fd: Fd, len: u64) {
        self.sizes.insert(fd.0, len);
        self.trace.ops.push(Op::Truncate { ino: fd.0, len });
    }
    pub fn fsync(&mut self, fd: Fd) {
        self.trace.ops.push(Op::Fsync { ino: fd.0 });
    }
    pub fn fsync_dir(&mut self) {
        self.trace.ops.push(Op::FsyncDir);
    }
    pub fn rename(&mut self, from: &str, to: &str) {
        if let Some(ino) = self.names.remove(from) {
            self.names.insert(to.into(), ino);
        }
        self.trace.ops.push(Op::Rename { from: from.into(), to: to.into() });
    }
    pub fn unlink(&mut self, name: &str) {
        self.names.remove(name);
        self.trace.ops.push(Op::Unlink { path: name.into() });
    }
    /// Everything recorded so far is the pre-existing, durable state; crashes are explored only after this point.
    pub fn start_here(&mut self) {
        self.trace.start = self.trace.ops.len();
    }
    pub fn marker(&mut self, text: &str) {
        self.trace.ops.push(Op::Marker(text.into()));
    }
}
