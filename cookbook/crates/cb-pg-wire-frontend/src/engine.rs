//! What a session needs from a database, and the adapter for the tiny SQL engine.

use tiny_sql_engine::{Database, Output, SqlError, Value, render_error};

/// A finished statement: the command tag, and rows if it returned any.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reply {
    pub tag: String,
    /// Column names with their type oids; `None` for statements that return no rows.
    pub cols: Option<Vec<(String, u32)>>,
    /// Text-format cells; `None` is SQL NULL.
    pub rows: Vec<Vec<Option<String>>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DbError {
    /// A five-character SQLSTATE: the class tells a client what kind of failure it was.
    pub code: &'static str,
    pub message: String,
}

pub trait Engine {
    fn run(&mut self, sql: &str) -> Result<Reply, DbError>;
}

pub const OID_BOOL: u32 = 16;
pub const OID_INT8: u32 = 20;
pub const OID_TEXT: u32 = 25;

#[derive(Default)]
pub struct SqlEngine {
    pub db: Database,
}

fn map_error(sql: &str, e: &SqlError) -> DbError {
    match e {
        SqlError::Parse { msg, .. } => DbError { code: "42601", message: format!("{}\n{}", msg, render_error(sql, e)) },
        SqlError::Type(m) => DbError { code: "42804", message: m.clone() },
        SqlError::Catalog(m) if m.contains("already exists") => DbError { code: "42P07", message: m.clone() },
        SqlError::Catalog(m) => DbError { code: "42P01", message: m.clone() },
        SqlError::Runtime(m) if m.contains("division") => DbError { code: "22012", message: m.clone() },
        SqlError::Runtime(m) => DbError { code: "22003", message: m.clone() },
    }
}

fn cell(v: &Value) -> Option<String> {
    match v {
        Value::Null => None,
        Value::Bool(b) => Some(if *b { "t" } else { "f" }.into()),
        other => Some(other.to_string()),
    }
}

impl Engine for SqlEngine {
    fn run(&mut self, sql: &str) -> Result<Reply, DbError> {
        match self.db.execute(sql).map_err(|e| map_error(sql, &e))? {
            Output::Created => Ok(Reply { tag: "CREATE TABLE".into(), cols: None, rows: vec![] }),
            Output::Inserted(n) => Ok(Reply { tag: format!("INSERT 0 {n}"), cols: None, rows: vec![] }),
            Output::Rows { cols, rows } => {
                // A column's type comes from its first non-NULL value; an empty or all-NULL column is reported as text.
                let oids: Vec<u32> = (0..cols.len())
                    .map(|i| {
                        rows.iter().find_map(|r| match &r[i] {
                            Value::Int(_) => Some(OID_INT8),
                            Value::Bool(_) => Some(OID_BOOL),
                            Value::Text(_) => Some(OID_TEXT),
                            Value::Null => None,
                        })
                        .unwrap_or(OID_TEXT)
                    })
                    .collect();
                let n = rows.len();
                Ok(Reply {
                    tag: format!("SELECT {n}"),
                    cols: Some(cols.into_iter().zip(oids).collect()),
                    rows: rows.iter().map(|r| r.iter().map(cell).collect()).collect(),
                })
            }
        }
    }
}
