//! O_DIRECT needs the buffer address, the file offset and the length all aligned to the device's logical block
//! (512 B or 4 KiB). `AlignedBuf` gives a 4 KiB aligned buffer from `std::alloc`. The flag values are the Linux ones.

use std::fs::{File, OpenOptions};
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;

pub use crate::buf::*;

#[cfg(any(target_arch = "aarch64", target_arch = "arm"))]
pub const O_DIRECT: i32 = 0o200000;
#[cfg(not(any(target_arch = "aarch64", target_arch = "arm")))]
pub const O_DIRECT: i32 = 0o40000;
pub const O_DSYNC: i32 = 0o10000;

/// Open for reading with O_DIRECT. `Err` when the file system refuses (tmpfs does).
pub fn open_direct_read(p: &Path) -> std::io::Result<File> {
    OpenOptions::new().read(true).custom_flags(O_DIRECT).open(p)
}

pub fn open_direct_write(p: &Path, dsync: bool) -> std::io::Result<File> {
    OpenOptions::new().read(true).write(true).create(true).custom_flags(O_DIRECT | if dsync { O_DSYNC } else { 0 }).open(p)
}
