//! The one error type. Every operation returns `Result<T, FsError>`: a typed error such as `NotFound` or
//! `NoSpace`, never a panic, even on a damaged disk.

use std::fmt;

/// Everything an operation can fail with.
#[derive(Debug, Clone, PartialEq)]
pub enum FsError {
    NotFound,
    Exists,
    NotDir,
    IsDir,
    NotEmpty,
    Invalid(&'static str),
    NameTooLong,
    NoSpace,
    NoInodes,
    FileTooBig,
    TxTooBig,
    BadMagic,
    BadChecksum,
    BadGeometry(String),
    Corrupt(String),
    Io(String),
    Crashed,
    /// A commit failed on the device. What reached the disk is unknown, so only a fresh mount may go on.
    Poisoned,
}
impl fmt::Display for FsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{self:?}")
    }
}
impl std::error::Error for FsError {}
pub(crate) type R<T> = Result<T, FsError>;
