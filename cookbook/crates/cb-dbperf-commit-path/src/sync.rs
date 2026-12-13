//! The call that makes written bytes durable, which is not the same call, or the same promise, on every system.
//!
//! `Std` is `File::sync_data`: `fdatasync` on Linux, and on Apple targets `fcntl(F_FULLFSYNC)`, which also asks the drive to
//! flush its own cache. The others exist to price what `F_FULLFSYNC` adds. On macOS a plain `fsync` or `fdatasync` returns
//! once the drive has the data in its cache: a power cut can still lose it, so they are not durability.

use std::fs::File;
use std::io;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Sync {
    #[default]
    Std,
    /// `fsync(2)`.
    Fsync,
    /// `fdatasync(2)`. On macOS the system has the call but no header declares it.
    #[cfg(target_os = "macos")]
    Fdatasync,
    /// `fcntl(F_BARRIERFSYNC)`: writes before it reach the media before writes after it; it does not wait for them.
    #[cfg(target_os = "macos")]
    Barrier,
}

#[cfg(unix)]
unsafe extern "C" {
    fn fsync(fd: i32) -> i32;
    #[cfg(target_os = "macos")]
    fn fdatasync(fd: i32) -> i32;
    #[cfg(target_os = "macos")]
    fn fcntl(fd: i32, cmd: i32, ...) -> i32;
}

/// From `<sys/fcntl.h>`.
#[cfg(target_os = "macos")]
const F_BARRIERFSYNC: i32 = 85;

impl Sync {
    pub fn run(self, f: &File) -> io::Result<()> {
        use std::os::fd::AsRawFd;
        let ret = match self {
            Sync::Std => return f.sync_data(),
            // SAFETY: these calls take an open descriptor, which `f` holds, and no memory.
            Sync::Fsync => unsafe { fsync(f.as_raw_fd()) },
            #[cfg(target_os = "macos")]
            // SAFETY: as above.
            Sync::Fdatasync => unsafe { fdatasync(f.as_raw_fd()) },
            #[cfg(target_os = "macos")]
            // SAFETY: as above; this command takes no third argument.
            Sync::Barrier => unsafe { fcntl(f.as_raw_fd(), F_BARRIERFSYNC) },
        };
        if ret == -1 { Err(io::Error::last_os_error()) } else { Ok(()) }
    }
}
