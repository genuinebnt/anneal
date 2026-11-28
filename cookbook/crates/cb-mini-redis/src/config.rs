//! Stage 5, the server's settings, and the hook that lets a check watch or fail each call to the disk.
//! The server itself always runs with the default hook, which does nothing.

use std::fs::File;
use std::io;
use std::path::PathBuf;
use std::sync::Arc;

use crate::protocol::Limits;

#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Fsync {
    Always,
    EverySec,
    No,
}

/// The places where durability depends on a call to the disk.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum IoOp {
    AppendSync,     // `always`: after an append
    EverySecSync,   // `everysec`: on the helper thread
    SyncerJoin,     // before waiting for that thread (no sync of its own)
    FinalSync,      // at shutdown
    FileSync,       // a new snapshot or log, before its rename
    DirSync,        // the directory, after a file in it was created or renamed
    TruncateSync,   // after cutting off a torn tail
    RewriteRenamed, // just after the rewritten log took its name (no sync of its own)
}

type HookFn = dyn Fn(IoOp) -> io::Result<()> + Send + Sync;

/// Lets a check watch these places and make them fail. The server itself uses the default, which does nothing.
/// Every sync goes through `sync_all`/`sync_data` here, so a call site cannot report a sync it does not make.
#[derive(Clone, Default)]
pub(crate) struct IoHook(pub(crate) Option<Arc<HookFn>>);

impl IoHook {
    pub(crate) fn at(&self, op: IoOp) -> io::Result<()> {
        self.0.as_ref().map_or(Ok(()), |hook| hook(op))
    }
    pub(crate) fn sync_all(&self, op: IoOp, file: &File) -> io::Result<()> {
        self.at(op)?;
        file.sync_all()
    }
    pub(crate) fn sync_data(&self, op: IoOp, file: &File) -> io::Result<()> {
        self.at(op)?;
        file.sync_data()
    }
}

#[derive(Clone)]
pub struct Config {
    pub(crate) io: IoHook,
    pub(crate) aof: Option<(PathBuf, Fsync)>,
    pub(crate) rdb: Option<PathBuf>,
    pub(crate) active_expire_every: Option<u32>, // run the sampling cycle every N executor ticks (10 ms each); None = off
    pub(crate) push_buffer: usize, // per-subscriber bounded queue; overflow disconnects the subscriber
    pub(crate) limits: Limits,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            io: IoHook::default(),
            aof: None,
            rdb: None,
            active_expire_every: Some(10),
            push_buffer: 4096,
            limits: Limits::default(),
        }
    }
}
