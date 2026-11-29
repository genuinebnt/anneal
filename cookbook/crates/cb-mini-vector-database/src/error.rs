//! The database's one error type, and its `Result`.

use thiserror::Error;

// ============================================================ errors ============================================================
#[derive(Debug, Error, PartialEq)]
pub enum DbError {
    #[error("unknown collection '{0}'")]
    NoCollection(String),
    #[error("collection '{0}' already exists")]
    CollectionExists(String),
    #[error("duplicate id {0}")]
    DuplicateId(u64),
    #[error("schema violation: {0}")]
    Schema(String),
    #[error("filter syntax error at byte {at}: {msg}")]
    FilterSyntax { at: usize, msg: String },
    #[error("bad query: {0}")]
    BadQuery(String),
    #[error("corrupt data: {0}")]
    Corrupt(&'static str),
    #[error("unsupported format version {0}")]
    Version(u32),
    /// The simulated process died. The handle is unusable: recover from the disk.
    #[error("crashed")]
    Crashed,
}
pub(crate) type Result<T> = std::result::Result<T, DbError>;
pub(crate) fn schema_err<T>(msg: impl Into<String>) -> Result<T> {
    Err(DbError::Schema(msg.into()))
}
