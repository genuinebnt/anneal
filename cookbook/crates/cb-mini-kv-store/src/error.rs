//! The store's one error type, and its `Result`.

use thiserror::Error;

#[derive(Debug, Error)]
pub enum KvError {
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
    #[error("corrupt data: {0}")]
    Corrupt(&'static str),
    #[error("the log is unusable after an earlier failure")]
    LogUnusable,
}
pub type Result<T> = std::result::Result<T, KvError>;
